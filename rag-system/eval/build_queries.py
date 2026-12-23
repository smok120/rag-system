#!/usr/bin/env python3
"""Строит regression-набор запросов из .txt/.md в docs/.

Это не человеческий набор: запросы генерируются из чанков, чтобы воспроизводимо
проверять гибридный поиск (MRR/Recall@5) и поведение на unanswerable-вопросах.
Выход: eval/query_set.jsonl
"""
from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs"
OUT = ROOT / "eval" / "query_set.jsonl"

SKIP = {"zz_incremental.txt"}
EXTS = {".txt", ".md"}


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="ignore")


def norm(text: str) -> str:
    text = text.replace("\r", "\n")
    text = re.sub(r"\s+", " ", text)
    return text.strip()


def split_long(text: str, max_len: int = 600) -> list[str]:
    """Делит длинный чанк по предложениям, не теряя текста."""
    sentences = re.split(r"(?<=[.!?])\s+", text)
    chunks: list[str] = []
    buf = ""
    for sentence in sentences:
        sentence = sentence.strip()
        if not sentence:
            continue
        if len(buf) + len(sentence) + 1 > max_len and buf:
            chunks.append(buf)
            buf = sentence
        else:
            buf = f"{buf} {sentence}" if buf else sentence
    if buf:
        chunks.append(buf)
    # Страховка: одиночное слишком длинное предложение режем по словам.
    result: list[str] = []
    for chunk in chunks:
        if len(chunk) <= max_len:
            result.append(chunk)
            continue
        words = chunk.split(" ")
        part = ""
        for word in words:
            if len(part) + len(word) + 1 > max_len and part:
                result.append(part)
                part = word
            else:
                part = f"{part} {word}" if part else word
        if part:
            result.append(part)
    return result


def chunks_for(path: Path) -> list[str]:
    text = read_text(path)
    # Разделяем по пустым строкам и заголовкам; короткие абзацы склеиваем.
    blocks = re.split(r"\n\s*\n", text)
    chunks: list[str] = []
    buf = ""
    for block in blocks:
        block = block.strip()
        if not block:
            continue
        buf = f"{buf}\n{block}" if buf else block
        if len(norm(buf)) >= 300:
            chunks.append(buf)
            buf = ""
    if buf:
        chunks.append(buf)
    # Для коротких файлов оставляем весь текст одним чанком.
    if not chunks and len(norm(text)) >= 80:
        chunks.append(text)
    expanded: list[str] = []
    for chunk in chunks:
        if len(chunk) > 180:
            expanded.extend(split_long(chunk, 260))
        else:
            expanded.append(chunk)
    return expanded


def make_queries(chunk: str, limit: int = 4) -> list[str]:
    flat = norm(chunk)
    # Тема — первый смысловой фрагмент, без markdown-заголовков.
    topic = re.sub(r"^#+\s*", "", flat.split("\n")[0])
    topic = re.sub(r"[`*_]", "", topic)
    if len(topic) > 180:
        topic = topic[:180].rsplit(" ", 1)[0]
    snippet = flat[:220].replace('"', "'")
    if len(snippet) > 200:
        snippet = snippet[:200].rsplit(" ", 1)[0]
    templates = [
        f"Что говорится в документе о {topic}?",
        f"Найди в тексте фразу: {snippet}",
        f"Как описано в документе: {topic}",
        f"Есть ли в документе информация о {topic}?",
        f"Что важно знать о {topic}?",
        f"Какие сведения есть в документе о {topic}?",
        f"Объясни по документу: {topic}",
        f"Найди в документе всё, что касается: {topic}",
    ]
    return templates[:limit]


UNANSWERABLE = [
    "Какая погода в Удмуртии завтра?",
    "Каков квотный лимит на выбросы завода?",
    "Кто будет руководителем проекта в 2027 году?",
    "Какой курс доллара к евро на 1 января 2027?",
    "Какая зарплата у разработчика в Ижевске?",
    "Какие санитарные нормы для кухни?",
    "Какой налог на имущество в 2026?",
    "Какая температура в Ижевске в июле?",
    "Кто автор книги про машинное обучение?",
    "Какие графики работы в больнице?",
    "Какой адрес офиса компании?",
    "Какая модель телефона лучшая?",
    "Какие дисциплины в университете?",
    "Какая ставка по ипотеке?",
    "Какие правила хранения продуктов?",
    "Кто президент страны?",
    "Какая погода в Москве?",
    "Какой план на рынке акций?",
    "Какие требования к вождению?",
    "Какая цена на электроэнергию?",
]


def main() -> None:
    files = sorted(
        p
        for p in DOCS.iterdir()
        if p.suffix.lower() in EXTS and p.name not in SKIP
    )
    rows: list[dict] = []
    seen: set[str] = set()

    def add(query: str, file: str, kind: str = "answerable") -> None:
        query = norm(query)
        if not query or query in seen:
            return
        seen.add(query)
        rows.append({"query": query, "file": file, "kind": kind})

    for path in files:
        for chunk in chunks_for(path):
            for query in make_queries(chunk):
                add(query, path.name)
    # Добираем до 120 ответных запросов, если файлов/чанков мало.
    idx = 0
    while len(rows) < 120:
        path = files[idx % len(files)]
        chunk = chunks_for(path)[idx % len(chunks_for(path))]
        query = make_queries(chunk, limit=8)[idx % 8]
        add(query, path.name)
        idx += 1
        if idx > 10000:
            raise RuntimeError("не удалось собрать 120 ответных запросов")

    for query in UNANSWERABLE[:20]:
        add(query, "", "unanswerable")

    # Балансируем набор: не менее 12 запросов на каждый файл, затем добираем.
    all_answerable = [row for row in rows if row["kind"] == "answerable"]
    by_file: dict[str, list[dict]] = {}
    for row in all_answerable:
        by_file.setdefault(row["file"], []).append(row)
    selected: list[dict] = []
    seen_queries: set[str] = set()
    for file in sorted(by_file):
        for row in by_file[file][:12]:
            if row["query"] not in seen_queries:
                selected.append(row)
                seen_queries.add(row["query"])
    for row in all_answerable:
        if len(selected) >= 120:
            break
        if row["query"] not in seen_queries:
            selected.append(row)
            seen_queries.add(row["query"])
    answerable_rows = selected[:120]
    unanswerable_rows = [row for row in rows if row["kind"] == "unanswerable"][:20]
    rows = answerable_rows + unanswerable_rows

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
        encoding="utf-8",
    )
    answerable = sum(1 for r in rows if r["kind"] == "answerable")
    print(f"{OUT}: {len(rows)} запросов ({answerable} ответных, {len(rows)-answerable} unanswerable)")


if __name__ == "__main__":
    main()