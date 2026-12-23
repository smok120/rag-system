# Локальные изменения gyrfalcon-fork

Это форк [lucasdmarshall/Gyrfalcon](https://github.com/lucasdmarshall/Gyrfalcon), используемый `rag-system` как path-зависимость.

## Источник

- upstream: `https://github.com/lucasdmarshall/Gyrfalcon.git`;
- базовый коммит: `543291b` (тег `v0.1.0`, «Build and run on Windows and Arm Linux (#13)»);
- локальный коммит: `4b60034` — «Add Russian analyzer and E5 mean-pooled embedder».

## Что изменено

1. В `crates/gyrfalcon/src/index.rs` добавлен `chunk_records_prepared`: создаёт записи для документов, которые уже размечены (по одному чанку на `Document`), без повторной нарезки.
2. В `crates/gyrfalcon/src/tombstone.rs` добавлен публичный `replace_document`: заменяет все живые чанки документа новыми предварительно размеченными документами и пишет tombstone/WAL-фрейм.

Эти изменения нужны `rag-system`, который сам режет документы на чанки и вызывает замену/добавление по `doc_id`.

## Лицензия

Apache-2.0 — см. `LICENSE`. Локальные правки добавлены в границах этой лицензии.