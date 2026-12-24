#!/bin/bash
# Скачивание всех зависимостей для Linux-запуска RAG-системы.
set -u
ROOT=/home/dm4593/1RUSTIK
LOG=$ROOT/linux/download.log
cd "$ROOT"

log() { echo "[$(date +%T)] $*" | tee -a "$LOG"; }

fetch() { # url dest size_expected(optional)
  local url="$1" dest="$2" expect="${3:-}"
  if [ -f "$dest.part" ]; then rm -f "$dest.part"; fi
  log "START $dest <- $url"
  if curl -fsSL --retry 3 --retry-delay 5 -C - -o "$dest.part" "$url"; then
    mv "$dest.part" "$dest"
    local actual=$(stat -c%s "$dest")
    if [ -n "$expect" ] && [ "$actual" != "$expect" ]; then
      log "WARN size mismatch $dest: got $actual, expected $expect"
    fi
    log "DONE  $dest ($actual bytes)"
  else
    log "FAIL  $dest (left .part for resume)"
    return 1
  fi
}

# 1. llama-server (Vulkan-сборка, RTX 5090) — b13683
fetch "https://github.com/ggml-org/llama.cpp/releases/download/b13683/llama-b13683-bin-ubuntu-vulkan-x64.tar.gz" "$ROOT/linux/llama-vulkan.tar.gz" 29504928

# 2. ONNX Runtime 1.31.0 (wheel, как в scripts/fetch-models.sh)
if [ ! -f "$ROOT/rag-system/lib/libonnxruntime.so" ]; then
  log "START onnxruntime wheel (pip)"
  mkdir -p "$ROOT/linux/tmp-ort"
  if python3 -m pip download --quiet --no-deps --only-binary=:all: -d "$ROOT/linux/tmp-ort" "onnxruntime==1.31.0" \
     || pip3 download --quiet --no-deps --only-binary=:all: -d "$ROOT/linux/tmp-ort" "onnxruntime==1.31.0"; then
    python3 -m zipfile -e "$ROOT"/linux/tmp-ort/onnxruntime-*.whl "$ROOT/linux/tmp-ort/extracted"
    cp "$ROOT"/linux/tmp-ort/extracted/onnxruntime/capi/libonnxruntime.so.* "$ROOT/rag-system/lib/libonnxruntime.so"
    rm -rf "$ROOT/linux/tmp-ort"
    log "DONE  libonnxruntime.so ($(stat -c%s "$ROOT/rag-system/lib/libonnxruntime.so") bytes)"
  else
    log "FAIL  onnxruntime wheel via pip; trying GitHub release fallback"
    fetch "https://github.com/microsoft/onnxruntime/releases/download/v1.31.0/onnxruntime-linux-x64-1.31.0.tgz" "$ROOT/linux/ort.tgz"
    tar -xzf "$ROOT/linux/ort.tgz" -C "$ROOT/linux/tmp-ort" 2>/dev/null || (mkdir -p "$ROOT/linux/tmp-ort" && tar -xzf "$ROOT/linux/ort.tgz" -C "$ROOT/linux/tmp-ort")
    cp "$ROOT"/linux/tmp-ort/onnxruntime-linux-x64-1.31.0/lib/libonnxruntime.so* "$ROOT/rag-system/lib/libonnxruntime.so" 2>/dev/null \
      || find "$ROOT/linux/tmp-ort" -name "libonnxruntime.so*" | head -1 | xargs cp "$ROOT/rag-system/lib/libonnxruntime.so"
    rm -rf "$ROOT/linux/tmp-ort" "$ROOT/linux/ort.tgz"
  fi
fi

# 3. Эмбеддер intfloat/multilingual-e5-small (ModelScope, HF заблокирован)
fetch "https://modelscope.cn/models/intfloat/multilingual-e5-small/resolve/master/onnx/model.onnx" "$ROOT/models/e5-small/model.onnx" 470268510
fetch "https://modelscope.cn/models/intfloat/multilingual-e5-small/resolve/master/onnx/tokenizer.json" "$ROOT/models/e5-small/tokenizer.json" 17082730

# 4. LLM Qwen3.5-2B Q4_K_M (ModelScope)
fetch "https://modelscope.cn/models/unsloth/Qwen3.5-2B-GGUF/resolve/master/Qwen3.5-2B-Q4_K_M.gguf" "$ROOT/models/Qwen3.5-2B-Q4_K_M.gguf"

log "ALL DOWNLOADS FINISHED (exit status above per file)"
ls -l "$ROOT/models" "$ROOT/models/e5-small" "$ROOT/rag-system/lib" "$ROOT/linux" 2>&1 | tee -a "$LOG"
