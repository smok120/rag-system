# Основа RAG-системы (2026-12-23)

Рабочее дерево: `E:\RAGRUST\rag-system`. Ядро — форк Gyrfalcon (`E:\RAGRUST/gyrfalcon-fork`) с русским анализатором `gyr-text-v1-ru` и эмбеддером `multilingual-e5-small` через ONNX Runtime (mean-пулинг, префиксы `query:`/`passage:`).

## Что работает

- Индексация `.txt`/`.md`/`.pdf`/`.docx` структурными чанками (заголовки, parent context, метаданные `file/path/type/status/date/heading/chunk_index`).
  - PDF: извлечение текстового слоя (`pdf-extract`), OCR нет.
  - DOCX: разбор `word/document.xml`, абзацы и стили заголовков (`Heading1`…); таблицы и колонтитулы не извлекаются.
- Гибридный поиск: BM25 + dense (e5) с взвешенным слиянием (`search.fusion: score`, dense_weight 0.55).
- Локальная LLM: `llama-server` отдельный процесс, модель Qwen3.5-2B Q4_K_M, CPU (`n_gpu_layers=0`), OpenAI-compatible `/v1/chat/completions`, стриминг SSE. Если процесс упал, приложение перезапускает его перед чатом; переключение режима тоже перезапускает llama-server.
- HTTP API (axum) на `127.0.0.1:8080`:
  - `GET /api/health` (статус, LLM, CSRF-токен);
  - `POST /api/search` (query, limit);
  - `POST /api/chat` (SSE, поиск контекста + ответ LLM);
  - `POST /api/index` (переиндексация/проверка хешей);
  - `GET /api/documents`, `GET /api/templates`;
  - `POST /api/documents/upload`, `POST /api/documents/delete`, `GET /api/documents/download/:name`;
  - `GET/PUT /api/settings`, `POST /api/settings/llm/mode`;
  - `GET /api/system`, `POST /api/system/detect`;
  - `POST /api/generate` — заполнение DOCX по шаблону (rdocx, read-back, скачивание).
- Безопасность API: проверка Host (loopback), Origin для мутирующих запросов, CSRF-токен `X-CSRF-Token`, лимит 10 чат-запросов/мин на клиента.
- CLI: `rag index`, `rag search`, `rag ask`, `rag split`, `rag generate`, `rag mode get|set`, `rag system detect`, `rag serve`.

## Запуск

```bat
cd /e/RAGRUST/rag-system
set ORT_DYLIB_PATH=E:\RAGRUST\models\ort\onnxruntime.dll
set GYR_ORT_EP=cpu
target\release\rag-system.exe index docs --rebuild
target\release\rag-system.exe serve
```

Проверка:

```bat
curl http://127.0.0.1:8080/api/health
curl -X POST http://127.0.0.1:8080/api/search -H "Content-Type: application/json" -H "X-CSRF-Token: <token>" -d "{\"query\":\"гибридный поиск\",\"limit\":3}"
```

Токен берётся из `/api/health` (`csrf_token`).

## Проверка

Сценарий `E:/RAGRUST/.tmp/api_e2e.py` (старт сервера, индексация, поиск, чат, перезапуск LLM, права, DOCX-генерация, инкрементальная замена и удаление документа) — 25 проверок, все проходят:

- поиск находит `structure.md`, `search.txt`, `pdf.txt` по смыслу;
- `/api/chat` отвечает по контексту и показывает источники (в CLI) / SSE-токены (в API);
- перезапуск LLM в режиме `cpu` работает, после перезапуска чат отвечает;
- без CSRF и с чужом Host — 403;
- изменение документа заменяет его чанки, удаление убирает документ, старая маркерная фраза не находится, новая — находится;
- `/api/generate` создаёт DOCX по `templates/raport.docx` + `raport.manifest.yaml`, скачивание отдаёт валидный .docx.

CLI: `rag index docs --rebuild` — 9 файлов, 26 чанков, epoch 1 (включая `sample.pdf`/`sample.docx`).

## Веб и CLI

Веб-интерфейс — SvelteKit (`rag-system/web`), сборка статики в `web/build`, раздаётся axum на `/` вместе с API. В интерфейсе есть экраны: чат с SSE-ответом и источниками, база знаний (список, загрузка файла, удаление, переиндексация), шаблоны (выбор шаблона, форма полей, генерация DOCX и скачивание), настройки (режим CPU/GPU/Авто, LLM/поиск) и система/диагностика. Темы тёмная/светлая, русский язык, без CDN.

CLI: `rag mode get`, `rag mode set cpu|gpu|auto`, `rag system detect`, `rag generate raport -f fio='...' -f text='...'`; сообщения на русском. `mode set` сохраняет режим в `config.yaml`; API `/api/settings/llm/mode` дополнительно перезапускает llama-server с новым `n_gpu_layers`.

Сборка веба: `cd rag-system/web && npm install && npm run build` (результат — `web/build`).

Проверка веба: `GET /` отдаёт интерфейс, загрузка/поиск/удаление тестового файла через API проходили; e2e — 25 проверок, `FAILED: 0`. Браузер: экран «Шаблоны» → выбор `raport` → заполнение 6 полей → «Сгенерировать DOCX» → «Скачать DOCX»; скачанный файл содержит все значения и не содержит плейсхолдеров.

## DOCX-генерация

- Модуль `src/docx.rs` использует `rdocx` 0.18: открывает шаблон, заменяет `{{field}}` (включая таблицы/колонтитулы), сохраняет результат, делает read-back через rdocx и проверяет значения; файлы старше 24 часов из `data/generated` удаляются.
- Демо-шаблон: `templates/raport.docx` + `templates/raport.manifest.yaml` (поля `fio`, `position`, `date`, `osnovanie`, `text`, `signature`; типы/обязательность/источник).
- API: `POST /api/generate` (`template`, `fields`) → `download_url`; `GET /api/documents/download/:name`.
- Пустые поля заполняются по `source`: `search` — поиск по `query` (по умолчанию имя поля), `llm` — ответ LLM по `prompt`; явные `fields` имеют приоритет. Если обязательное поле осталось пустым (LLM недоступен или в контексте нет данных), `/api/generate` возвращает 422 и не создаёт файл.
- CLI: `rag generate raport -f fio=... -f date=... ...`.
- Тест: 6 замен, в результате нет плейсхолдеров, значения присутствуют в `word/document.xml`; e2e проверяет 200 и скачивание; автозаполнение проверено на `fio/position/date` с подстановкой `osnovanie` и `text`.

## Что реализовано (сверх исходного плана)

1. **Инкрементальная индексация** — `store::sync` сравнивает SHA-256; изменённый файл заменяется через `replace_document` (старые чанки уходят в tombstone в том же WAL/манифесте), удалённый файл удаляется целиком. Полная пересборка остаётся для `--rebuild`; e2e проверяет замену и удаление.
2. **Vulkan/GPU** — `src/gpu.rs` читает `vulkaninfo --summary`, для NVIDIA дополняет VRAM через `nvidia-smi`; `/api/system` и `/api/system/detect` отдают устройства. Режимы `auto`/`gpu` запускают llama-server с `-ngl 99`; при сбое GPU/поднятии переключаются на CPU. Проверено на RTX 4050 (6 GB) и Intel Iris Xe; чат работает в `gpu` и `cpu`.
3. **Автозаполнение** — `search`/`llm` заполняют пустые поля; обязательное поле, которое осталось пустым, даёт 422 и не создаёт DOCX. e2e и ручной тест подтвердили подстановку `osnovanie` (search) и `text` (LLM).
4. **Защита от выдумок** — `/api/chat` при `best_score < 0.60` отвечает готовым отказом без LLM; при более высоком рейтинге используется строгий промпт «ответи ровно: В документах нет данных для ответа» и запрет внешних фактов. В прогоне 140 запросов это даёт denial_rate 1.000 и false_positive_rate 0.000. Скорость ограничена 120 запросами/мин на IP (было 10/мин, из-за чего benchmark получал 429).

## Качество и набор запросов

`eval/build_queries.py` генерирует 120 ответных и 20 unanswerable-запросов из корпуса (140 всего); `eval/benchmark.py` считает MRR@10, Recall@5, долю unanswerable с результатами и denial_rate через `/api/chat`. Последний полный прогон: MRR@10 = 1.000, Recall@5 = 1.000, denial_rate = 1.000 (20/20), false_positive_rate = 0.000, `unanswerable_with_results_rate` = 1.000 (поиск всегда что-то находит, но чат отказывается отвечать). MRR/Recall = 1.0 на маленьком синтетическом наборе с подстроками — это регрессионный сигнал, а не доказательство человеческого качества; набор сгенерирован из документов, а не размечен людьми; для диплома нужна ручная проверка/дополнение. Результаты прогона — `eval/last_run.json`.

## Что ещё не сделано (сознательно/следующие шаги)

1. **Качество ответов** — 2B-модель на CPU может выдумывать; промпт просит опираться только на контекст. Автоматический оценщик ответов не настроен, denial_rate — прокси по ключевым формулировкам.
2. **Человеческий эталон** — набор 140 запросов сгенерирован, а не размечен людьми; для ТZ желательно добавить 30–50 ручных вопросов и оценку точности/полноты.

## Известные ограничения качества

- 2B Q4 на CPU: ~12 ток/с (spike), ответ на вопрос — десятки секунд.
- Стриминг иногда приходит по одному символу на событие; клиент склеивает `data:` — текст корректный, но событий много.
- PDF/DOCX-структура (заголовки/таблицы) не извлекается полностью: PDF — только текст без заголовков, DOCX — абзацы и заголовки без таблиц/колонтитулов. OCR и извлечение текста из сканов не реализованы.