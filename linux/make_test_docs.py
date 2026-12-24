#!/usr/bin/env python3
"""Генератор 20 тестовых документов (md/txt/pdf/docx) для проверки RAG-системы.

Каждый документ — отдельная тема с уникальными «фактами» (коды, даты, числа),
чтобы поиск можно было проверить точным запросом.
"""
import zipfile
from pathlib import Path

from fpdf import FPDF

OUT = Path("/home/dm4593/1RUSTIK/rag-system/docs/test20")
OUT.mkdir(parents=True, exist_ok=True)
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"

# (имя без расширения, формат, тема-заголовок, тело)
DOCS = [
    ("t01-vulkan", "md", "Вулкан-подсистема",
     "Модуль Вулкан-подсистемы использует драйвер версии 4.370. Инициализация происходит через функцию vulk_init_v4370. Таймаут ожидания GPU составляет 3400 миллисекунд, код ошибки — VK_ERR_3400. Поддерживаются только дискретные адаптеры с видеопамятью от 8 гигабайт."),
    ("t02-bm25", "md", "Алгоритм BM25",
     "Параметры BM25: k1 равен 1.5, b равен 0.75. Инвертированный индекс хранит частоты термов в формате varint. Максимальная длина чанка — 512 токенов, перекрытие — 64 токена. Код конфигурации BM25-915."),
    ("t03-embedding", "md", "Эмбеддинг-модель",
     "Модель эмбеддингов e5-small имеет размерность 384 вектора. Нормализация — L2, масштабирование 0.01. Кэш эмбеддингов хранится в файле emb_cache.bin. Код модели EMB-384X."),
    ("t04-llm", "md", "LLM-инференс",
     "Инференс LLM использует квантование Q4_K_M с точностью 4 бита. Контекстное окно — 4096 токенов, температура 0.2, топ-p 0.9. Код конфигурации LLM-Q4K."),
    ("t05-chunker", "md", "Разбиение на чанки",
     "Чанкер разбивает текст по абзацам с максимальным размером 1200 символов. Минимальный размер чанка — 128 символов, иначе чанки склеиваются. Код модуля CHK-1200."),
    ("t06-retrieval", "md", "Ретривал и ранжирование",
     "Гибридный ретривал смешивает BM25 и плотные эмбеддинги с весом 0.4 для BM25 и 0.6 для dense. Порог отсечения — 0.60, ниже него ответ не формируется. Код ранжирования RET-46."),
    ("t07-pdf-parser", "md", "Парсер PDF",
     "Парсер PDF поддерживает версии 1.4-2.0, извлекает текст через xref-таблицу. Сжатие потоков — FlateDecode. Максимальный размер файла — 50 мегабайт. Код парсера PDF-1420."),
    ("t08-docx-parser", "md", "Парсер DOCX",
     "Парсер DOCX читает word/document.xml из zip-архива. Таблицы преобразуются в markdown, изображения игнорируются. Код парсера DOCX-ZIP."),
    ("t09-server", "md", "Веб-сервер",
     "Веб-сервер слушает порт 8080 по умолчанию. CSRF-токен генерируется на каждый запрос health. Таймаут соединения — 30 секунд, размер пула — 64. Код сервера SRV-8080."),
    ("t10-index", "md", "Хранилище индекса",
     "Индекс хранится в формате SQLite с WAL-режимом. Эксклюзивная блокировка пишущего процесса предотвращает конфликты. Код хранилища IDX-WAL."),
    ("t11-gpu-detect", "txt", "Определение GPU",
     "Модуль определения GPU парсит вывод команды vulkaninfo в режиме summary. Ищет строку deviceName и deviceType. Если устройство не найдено — система работает на CPU. Код модуля GPU-DETECT."),
    ("t12-onnx", "txt", "ONNX Runtime",
     "ONNX Runtime загружается динамически через переменную окружения ORT_DYLIB_PATH. Провайдер вычислений выбирается переменной GYR_ORT_EP, по умолчанию cpu. Код модуля ONNX-DYN."),
    ("t13-csrf", "txt", "Защита CSRF",
     "Защита от CSRF работает через токен в заголовке X-CSRF-Token. Токен выдаётся GET-запросом к health-эндпоинту и живёт 24 часа. Код защиты CSRF-24H."),
    ("t14-sse", "txt", "Стриминг ответов",
     "Ответы чата передаются потоком SSE с префиксом data: в каждой строке. Финальное событие — data: [DONE]. Таймаут стрима — 120 секунд. Код стрима SSE-120."),
    ("t15-frontmatter", "txt", "Фронтматтер markdown",
     "Фронтматтер в файлах markdown вырезается перед индексацией. Ключи из блока --- сохраняются как метаданные чанка. Код модуля FM-STRIP."),
    ("t16-dedup", "txt", "Дедупликация",
     "Дедупликация чанков работает по SHA-256 хэшу текста. Повторные файлы с одинаковым хэшем не индексируются повторно. Код модуля DEDUP-SHA."),
    ("t17-epoch", "txt", "Версионирование индекса",
     "Каждая индексация увеличивает номер эпохи на единицу. Старые эпохи удаляются при переполнении хранилища. Код версионирования EPOCH-N."),
    ("t18-log", "txt", "Система логирования",
     "Логи пишутся в файл server.out с уровнем info по умолчанию. Вращение логов — при размере 10 мегабайт, хранится 5 архивов. Код логирования LOG-10M."),
    ("t19-config", "pdf", "Загрузка конфигурации",
     "Конфигурация загружается из YAML-файла, указанного аргументом --config. Все относительные пути разрешаются от каталога конфигурационного файла. Код загрузки CFG-YAML."),
    ("t20-backup", "pdf", "Резервное копирование",
     "Резервные копии индекса создаются раз в сутки в 03:00. Хранение — 7 последних копий, шифрование AES-256. Код резервного копирования BAK-7D."),
]


def make_pdf(name: str, title: str, body: str) -> None:
    pdf = FPDF()
    pdf.add_font("DejaVu", "", FONT)
    pdf.set_font("DejaVu", size=12)
    pdf.add_page()
    pdf.cell(0, 10, title, new_x="LMARGIN", new_y="NEXT")
    pdf.multi_cell(0, 7, body)
    pdf.output(str(OUT / f"{name}.pdf"))


def make_docx(name: str, title: str, body: str) -> None:
    xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        "<w:body>"
        f'<w:p><w:r><w:t xml:space="preserve">{title}</w:t></w:r></w:p>'
        f'<w:p><w:r><w:t xml:space="preserve">{body}</w:t></w:r></w:p>'
        "</w:body></w:document>"
    )
    with zipfile.ZipFile(OUT / f"{name}.docx", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml",
                   '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                   '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                   '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                   '<Default Extension="xml" ContentType="application/xml"/>'
                   '<Override PartName="/word/document.xml" '
                   'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
                   "</Types>")
        z.writestr("_rels/.rels",
                   '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                   '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>'
                   "</Relationships>")
        z.writestr("word/document.xml", xml)


for name, fmt, title, body in DOCS:
    if fmt == "md":
        (OUT / f"{name}.md").write_text(f"# {title}\n\n{body}\n", encoding="utf-8")
    elif fmt == "txt":
        (OUT / f"{name}.txt").write_text(f"{title}\n{'=' * len(title)}\n\n{body}\n", encoding="utf-8")
    elif fmt == "pdf":
        make_pdf(name, title, body)
    elif fmt == "docx":
        make_docx(name, title, body)

print(f"Создано {len(DOCS)} файлов в {OUT}")
for p in sorted(OUT.iterdir()):
    print(f"  {p.name}  {p.stat().st_size} B")
