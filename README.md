# rag-system

Локальный RAG-система на Rust: BM25 + dense-эмбеддинги, `llama-server`, веб-интерфейс SvelteKit и генерация DOCX.

## Структура

- `rag-system/` — исходники, конфиг, индекс, статика и шаблоны;
- `gyrfalcon-fork/` — локальный форк движка гибридного поиска Gyrfalcon, на который ссылается `rag-system/Cargo.toml`;
- `models/README.md` — какие модели нужны; сами веса не в репозитории.

## Про форк

`gyrfalcon-fork` — форк проекта [lucasdmarshall/Gyrfalcon](https://github.com/lucasdmarshall/Gyrfalcon) (Apache-2.0). В нём есть локальные изменения под этот проект: русский анализатор и E5 mean-pooled эмбеддер, а также поддержка предварительно размеченных документов и их замены. Подробности — в `gyrfalcon-fork/FORK_CHANGES.md`.

`rag-system` использует `gyrfalcon` как библиотеку для индексации и поиска: BM25 и dense-векторы ищутся параллельно, затем результаты объединяются. Модели эмбеддингов и LLM лежат отдельно в `models/`.

## Сборка

Из корня репозитория:

```sh
cd rag-system
cargo build --release
```

Путь `../gyrfalcon-fork/crates/gyrfalcon` в `rag-system/Cargo.toml` теперь соответствует структуре репозитория. Запуск и сценарии — в `rag-system/DEMO.md`.

Модели и Windows-бинарники не включены: для работы нужны `models/Qwen3.5-2B-Q4_K_M.gguf`, `models/e5-small/model.onnx`, `models/e5-small/tokenizer.json` и бинарник/библиотека ONNX Runtime.
