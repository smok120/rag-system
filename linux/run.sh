#!/bin/bash
# Запуск RAG-системы на Linux.
#   ./linux/run.sh            — индексация (если пустая) + веб-сервер
#   ./linux/run.sh index      — только индексация
#   ./linux/run.sh serve      — только сервер
#   ./linux/run.sh ask "вопрос"
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RS="$ROOT/rag-system"
BIN="$RS/target/release/rag-system"

# --- окружение ---
export ORT_DYLIB_PATH="$RS/lib/libonnxruntime.so"
# onnxruntime из pip — CPU-сборка: CUDA/OpenVINO EP не нужны (иначе орт будет искать их).
export GYR_ORT_EP=cpu
# vulkaninfo для GPU-детекта (gpu.rs) — наш, собранный без sudo.
export PATH="$RS/bin:$PATH"

[ -x "$BIN" ] || { echo "Бинарник не найден: $BIN. Сначала: cd $RS && cargo build --release"; exit 1; }
[ -f "$ORT_DYLIB_PATH" ] || { echo "Нет $ORT_DYLIB_PATH — прогоните linux/download.sh"; exit 1; }
[ -x "$RS/bin/llama-server" ] || { echo "Нет llama-server — прогоните linux/download.sh"; exit 1; }

CFG="$RS/config-linux.yaml"

CMD="${1:-serve}"
case "$CMD" in
  index)
    shift
    [ $# -ge 1 ] || { echo "Использование: $0 index <путь>"; exit 1; }
    "$BIN" --config "$CFG" index "$@"
    ;;
  serve)
    # Индексация, если индекс пустой
    if ! grep -q '"bm25_num_docs":[1-9]' "$RS/data/index/manifest.json" 2>/dev/null; then
      echo ">>> Индекс пуст — индексирую docs/"
      "$BIN" --config "$CFG" index "$RS/docs"
    fi
    exec "$BIN" --config "$CFG" serve
    ;;
  *)
    shift
    exec "$BIN" --config "$CFG" "$CMD" "$@"
    ;;
esac
