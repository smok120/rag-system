#!/bin/bash
# Собирает бинарник vulkaninfo (для GPU-детекта rag-system, gpu.rs) без sudo.
set -eu
ROOT=/home/dm4593/1RUSTIK
WORK=$ROOT/linux/vkbuild
PREFIX=$WORK/prefix
TAG=vulkan-sdk-1.4.370.0

if [ -x "$ROOT/rag-system/bin/vulkaninfo" ]; then
  echo "vulkaninfo уже собран"; exit 0
fi

mkdir -p "$PREFIX" "$WORK"
cd "$WORK"

# --- Vulkan-Headers (с cmake-конфигами) ---
[ -d "Vulkan-Headers-$TAG" ] || {
  curl -fsSL -o vulkan-headers.tar.gz "https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/$TAG.tar.gz"
  tar -xzf vulkan-headers.tar.gz
}
rm -rf headers-build && mkdir headers-build && cd headers-build
cmake "../Vulkan-Headers-$TAG" -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_INSTALL_PREFIX="$PREFIX" > cmake.log 2>&1 || { tail -20 cmake.log; exit 1; }
cmake --build . --target install -j"$(nproc)" > build.log 2>&1 || { tail -20 build.log; exit 1; }
cd "$WORK"

# --- Vulkan-Tools (vulkaninfo) ---
[ -d "Vulkan-Tools-$TAG" ] || {
  curl -fsSL -o vulkan-tools.tar.gz "https://github.com/KhronosGroup/Vulkan-Tools/archive/refs/tags/$TAG.tar.gz"
  tar -xzf vulkan-tools.tar.gz
}
# libvulkan.so для линковки (в системе только .so.1)
[ -e "$WORK/libvulkan.so" ] || ln -sf /lib/x86_64-linux-gnu/libvulkan.so.1 "$WORK/libvulkan.so"

rm -rf build && mkdir build && cd build
cmake "../Vulkan-Tools-$TAG" \
  -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_TESTS=OFF \
  -DBUILD_CUBE=OFF \
  -DBUILD_ICD=OFF \
  -DBUILD_WSI_XLIB_SUPPORT=OFF \
  -DBUILD_WSI_WAYLAND_SUPPORT=OFF \
  -DBUILD_WSI_DIRECTFB_SUPPORT=OFF \
  -DUPDATE_DEPS=OFF \
  -DCMAKE_PREFIX_PATH="$PREFIX" \
  -DCMAKE_C_FLAGS="-L$WORK" \
  -DCMAKE_INSTALL_PREFIX="$ROOT/rag-system/bin" \
  > cmake.log 2>&1 || { tail -30 cmake.log; exit 1; }
cmake --build . --target vulkaninfo -j"$(nproc)" > build.log 2>&1 || { tail -30 build.log; exit 1; }
cp "$WORK"/build/vulkaninfo/vulkaninfo "$ROOT/rag-system/bin/vulkaninfo"
chmod +x "$ROOT/rag-system/bin/vulkaninfo"
echo "=== проверка ==="
"$ROOT/rag-system/bin/vulkaninfo" --summary 2>&1 | head -20
