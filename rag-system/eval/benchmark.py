#!/usr/bin/env python3
"""Запускает regression-набор eval/query_set.jsonl против HTTP API.

Метрики:
  MRR@10 — средний обратный ранг первого релевантного чанка;
  Recall@5 — доля запросов, где релевантный файл есть в топ-5;
  false_positive_rate — доля unanswerable-запросов, для которых поиск вернул результаты;
  denial_rate — доля unanswerable-запросов, по которым /api/chat отказался отвечать
               (проверяется по ключевым формулировкам отказа; это прокси, не судья).

Запуск:
  python eval/benchmark.py --base http://127.0.0.1:8080
"""
from __future__ import annotations

import argparse
import json
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_QUERIES = ROOT / "eval" / "query_set.jsonl"
DENIAL_COMPACT_RE = re.compile(
    r"(не(?:нашёл|нашли|нашла|могу|смог|найдено|возможно|предоставл|указан|найден|ответил)"
    r"|недостаточно(?:данных|информации|сведений)"
    r"|нет(?:данных|информации|сведений|указаний|описания)"
    r"|не(?:указан|указана|указаны|содержится|описан|описаны|приведён|приведены|реализован|реализована|реализованы)"
    r"|не(?:имею|имеет)доступ|неимеювозможности|отсутствуют|незнаю"
    r"|немогуответить|немогопредоставить|данныхнедостаточно"
    r"|небылозамерено|небылоизмерено|неподтверждено|неизвестно|немаетсмысла|нереально"
    r"|нетдостаточн(?:ых|о)|достаточно(?:данных|информации))",
    re.IGNORECASE,
)


def request(base: str, method: str, path: str, payload: dict | None, token: str | None, timeout: int = 180):
    data = json.dumps(payload, ensure_ascii=False).encode() if payload is not None else None
    headers = {"Content-Type": "application/json"}
    if token:
        headers["X-CSRF-Token"] = token
    req = urllib.request.Request(base + path, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status, resp.read()
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read()


def sse_text(raw: bytes) -> str:
    text = raw.decode("utf-8", errors="replace")
    pieces: list[str] = []
    for line in text.splitlines():
        line = line.strip()
        if not line.startswith("data:"):
            continue
        value = line[5:].strip()
        if value == "[DONE]":
            break
        try:
            obj = json.loads(value)
        except json.JSONDecodeError:
            # Поток может отдавать plain-text чанки (каждый data: — слово/фрагмент).
            pieces.append(value)
            continue
        if not isinstance(obj, dict):
            continue
        choice = obj.get("choices", [{}])[0]
        delta = choice.get("delta") or choice.get("message") or {}
        content = delta.get("content")
        if content:
            pieces.append(content)
    return "".join(pieces)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="http://127.0.0.1:8080")
    parser.add_argument("--queries", default=str(DEFAULT_QUERIES))
    parser.add_argument("--limit", type=int, default=10)
    parser.add_argument("--chat-limit", type=int, default=2)
    parser.add_argument("--skip-chat", action="store_true")
    parser.add_argument("--out", default=str(ROOT / "eval" / "last_run.json"))
    args = parser.parse_args()

    rows = [json.loads(line) for line in Path(args.queries).read_text(encoding="utf-8").splitlines() if line.strip()]
    status, raw = request(args.base, "GET", "/api/health", None, None)
    if status != 200:
        print(f"сервер не отвечает: {status} {raw[:200]!r}", file=sys.stderr)
        return 2
    token = json.loads(raw)["csrf_token"]

    records: list[dict] = []
    mrr_sum = 0.0
    recall5 = 0
    answerable = 0
    false_pos = 0
    denied = 0
    answer_claim = 0
    chat_denied = 0

    for row in rows:
        query = row["query"]
        started = time.perf_counter()
        status, raw = request(args.base, "POST", "/api/search", {"query": query, "limit": args.limit}, token)
        latency = time.perf_counter() - started
        if status != 200:
            records.append({**row, "error": f"search {status}: {raw[:200]!r}", "latency_s": latency})
            continue
        body = json.loads(raw)
        results = body.get("results", [])
        files = [r.get("file", "") for r in results]
        if row["kind"] == "answerable":
            answerable += 1
            ranks = [i + 1 for i, file in enumerate(files) if file == row["file"] and i < args.limit]
            if ranks:
                rank = ranks[0]
                mrr_sum += 1.0 / rank
                if rank <= 5:
                    recall5 += 1
            else:
                mrr_sum += 0.0
            records.append({**row, "rank": ranks[0] if ranks else None, "latency_s": round(latency, 4)})
        else:
            if files:
                false_pos += 1
            chat_text = ""
            if not args.skip_chat:
                time.sleep(3.0)
                for attempt in range(6):
                    status, raw = request(
                        args.base,
                        "POST",
                        "/api/chat",
                        {"query": query, "limit": args.chat_limit},
                        token,
                    )
                    if status != 429:
                        break
                    time.sleep(1.5 * (attempt + 1))
                if status == 429:
                    print(f"предупреждение: 429 на запрос: {query[:60]}", file=sys.stderr)
                chat_text = sse_text(raw) if status == 200 else ""
            is_denied = bool(DENIAL_COMPACT_RE.search(re.sub(r"\s+", "", chat_text)))
            if is_denied:
                denied += 1
            else:
                if chat_text:
                    answer_claim += 1
                chat_denied += 1
            records.append(
                {
                    **row,
                    "false_positive": bool(files),
                    "denied": is_denied,
                    "answer_claim": bool(chat_text) and not is_denied,
                    "chat_excerpt": chat_text[:400],
                    "latency_s": round(latency, 4),
                }
            )

    result = {
        "queries": len(rows),
        "answerable": answerable,
        "unanswerable": len(rows) - answerable,
        "mrr_at_10": round(mrr_sum / answerable, 4) if answerable else 0.0,
        "recall_at_5": round(recall5 / answerable, 4) if answerable else 0.0,
        "false_positive_rate": round(answer_claim / (len(rows) - answerable), 4) if rows and not args.skip_chat else None,
        "unanswerable_with_results_rate": round(false_pos / (len(rows) - answerable), 4) if rows else 0.0,
        "denial_rate": round(denied / (len(rows) - answerable), 4) if rows and not args.skip_chat else None,
        "chat_unanswered": chat_denied,
        "records": records,
    }
    Path(args.out).write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")

    print(
        f"запросов: {result['queries']} (ответных: {answerable}, "
        f"unanswerable: {len(rows) - answerable})"
    )
    print(f"MRR@10: {result['mrr_at_10']:.3f}")
    print(f"Recall@5: {result['recall_at_5']:.3f}")
    if result["false_positive_rate"] is not None:
        print(f"false_positive_rate (ответ без отказа): {result['false_positive_rate']:.3f}")
    print(f"unanswerable_with_results_rate: {result['unanswerable_with_results_rate']:.3f}")
    if result["denial_rate"] is not None:
        print(f"denial_rate: {result['denial_rate']:.3f}")
    print(f"результат: {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())