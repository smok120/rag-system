# Модели

Веса моделей в репозиторий не включены (слишком большие и не пересобираются из исходников).

Положите рядом с `rag-system/`:

- `models/Qwen3.5-2B-Q4_K_M.gguf` — LLM для `llama-server`;
- `models/e5-small/model.onnx` и `models/e5-small/tokenizer.json` — эмбеддер;
- `models/ort/onnxruntime.dll` (Windows) или Linux-библиотека `libonnxruntime.so`.

На Linux вместо `.dll` нужен `.so`; путь в `config.yaml` (`../models/...`) относительно папки `rag-system`.
