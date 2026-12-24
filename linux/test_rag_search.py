#!/usr/bin/env python3
"""Тест RAG: поиск по уникальным кодам из 20 тестовых файлов + чат."""
import json
import urllib.request

BASE = "http://127.0.0.1:8080"


def post(path, body):
    req = urllib.request.Request(
        BASE + path, data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json", "X-CSRF-Token": TOKEN})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read().decode()


TOKEN = json.load(urllib.request.urlopen(BASE + "/api/health", timeout=10))["csrf_token"]

# (запрос, ожидаемый файл, уникальный код-маркер)
CASES = [
    ("какой таймаут ожидания GPU в вулкан-подсистеме", "t01-vulkan", "3400"),
    ("какие параметры k1 и b у BM25", "t02-bm25", "1.5"),
    ("какова размерность векторов e5-small", "t03-embedding", "384"),
    ("какое квантование использует инференс LLM", "t04-llm", "Q4_K_M"),
    ("какой максимальный размер чанка у чанкера", "t05-chunker", "1200"),
    ("какие веса у гибридного ретривала", "t06-retrieval", "0.6"),
    ("какие версии PDF поддерживает парсер", "t07-pdf-parser", "FlateDecode"),
    ("что читает парсер DOCX из архива", "t08-docx-parser", "document.xml"),
    ("на каком порту слушает веб-сервер", "t09-server", "8080"),
    ("в каком формате хранится индекс", "t10-index", "WAL"),
    ("какую команду парсит модуль определения GPU", "t11-gpu-detect", "vulkaninfo"),
    ("какая переменная задаёт путь к ONNX Runtime", "t12-onnx", "ORT_DYLIB_PATH"),
    ("как долго живёт CSRF-токен", "t13-csrf", "24 часа"),
    ("какое финальное событие у SSE-стрима", "t14-sse", "[DONE]"),
    ("что происходит с фронтматтером при индексации", "t15-frontmatter", "FM-STRIP"),
    ("по какому хэшу работает дедупликация", "t16-dedup", "SHA-256"),
    ("как увеличивается номер эпохи", "t17-epoch", "единицу"),
    ("какой размер вращает логи", "t18-log", "10 мегабайт"),
    ("от какого каталога разрешаются пути в конфиге", "t19-config", "YAML"),
    ("как часто создаются резервные копии индекса", "t20-backup", "AES-256"),
]

ok = 0
print(f"{'#':<3} {'запрос':<48} {'ожидалось':<16} {'факт (top1)':<16} {'score':<7} код")
for i, (q, expect, marker) in enumerate(CASES, 1):
    d = json.loads(post("/api/search", {"query": q}))
    res = d["results"]
    top = res[0] if res else None
    fname = top["file"].split("/")[-1] if top else "-"
    score = f"{top['score']:.2f}" if top else "-"
    # маркер должен быть в тексте top-3
    blob = " ".join(r["text"] for r in res[:3])
    hit = marker.lower() in blob.lower()
    good = fname.startswith(expect.split("-")[0] + "-") or expect in fname
    if good and hit:
        ok += 1
    print(f"{i:<3} {q[:46]:<48} {expect:<16} {fname:<16} {score:<7} {'OK' if hit else 'MISS'}")

print(f"\nПоиск: {ok}/20 совпадений (файл + маркер в top-3)")
