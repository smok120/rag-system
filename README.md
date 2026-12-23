# rag-system

Локальный RAG-система на Rust: BM25 + dense-эмбеддинги, `llama-server`, веб-интерфейс SvelteKit и генерация DOCX.

## Структура

- `rag-system/` — исходники, конфиг, индекс, статика и шаблоны;
- `models/README.md` — какие модели нужны; сами веса не в репозитории;
- `../gyrfalcon-fork` — локальный форк, на который ссылается `rag-system/Cargo.toml`.

## Важно

Форк `gyrfalcon-fork` намеренно **не** включён в этот репозиторий. `rag-system/Cargo.toml` использует path-зависимость `../gyrfalcon-fork/crates/gyrfalcon`, поэтому для сборки рядом с репозиторием нужно иметь этот форк (или изменить path).

Модели и Windows-бинарники тоже не включены. Инструкция по запуску — в `rag-system/DEMO.md`.
