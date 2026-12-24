# Linux-запуск RAG-системы

## Что уже готово

| Файл | Путь | Источник |
|------|------|----------|
| llama-server (Vulkan) | `rag-system/bin/llama-server` | llama.cpp b13683, ubuntu-vulkan-x64 |
| vulkaninfo | `rag-system/bin/vulkaninfo` | собран из Vulkan-Tools 1.4.370 (без sudo) |
| ONNX Runtime | `rag-system/lib/libonnxruntime.so` | pip onnxruntime==1.31.0 (CPU) |
| Эмбеддер model.onnx | `models/e5-small/model.onnx` | ModelScope intfloat/multilingual-e5-small |
| Эмбеддер tokenizer | `models/e5-small/tokenizer.json` | ModelScope intfloat/multilingual-e5-small |
| LLM (Qwen3.5-2B) | `models/Qwen3.5-2B-Q4_K_M.gguf` | ModelScope unsloth/Qwen3.5-2B-GGUF |

## Запуск

```bash
# Веб-сервер + автоиндексация (если индекс пустой)
./linux/run.sh serve

# Только индексация каталога
./linux/run.sh index /путь/к/документам

# Поиск
./linux/run.sh search "запрос"

# Вопрос (RAG: поиск + LLM-ответ)
./linux/run.sh ask "вопрос"
```

Веб-интерфейс: `http://127.0.0.1:8080/`
Health check:  `http://127.0.0.1:8080/api/health`

## Переменные окружения (ставятся автоматически в run.sh)

| Переменная | Значение | Зачем |
|------------|----------|-------|
| `ORT_DYLIB_PATH` | `rag-system/lib/libonnxruntime.so` | Динамическая загрузка ONNX Runtime |
| `GYR_ORT_EP` | `cpu` | CPU-сборка ORT (без CUDA/OpenVINO) |
| `PATH` | +`rag-system/bin` | Для vulkaninfo (GPU-детект) |

## Конфиг

`rag-system/config-linux.yaml` — отличается от `config.yaml` только:
```yaml
llm:
  server_path: bin/llama-server   # без .exe
```

## GPU

- llama-server работает на Vulkan (RTX 5090, `-ngl 99`)
- vulkaninfo собран локально в `rag-system/bin/` — GPU-детект работает
- Эмбеддер (ONNX) — CPU (pip-сборка без CUDA EP)

## Пересборка

```bash
# Только Rust-бинарник
cd rag-system && cargo build --release

# vulkaninfo (если сломался)
bash linux/build-vulkaninfo.sh

# Все зависимости заново
bash linux/download.sh
```
