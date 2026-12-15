#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=target/ai
dist=src-tauri/ai-dist
assets=$dist/resources
mkdir -p "$assets" "$work"

fetch() {
  local url=$1 file=$2 digest=$3
  if [[ ! -f "$file" ]]; then
    curl -fLsS --retry 3 "$url" -o "$file.part"
    echo "$digest  $file.part" | shasum -a 256 -c -
    mv "$file.part" "$file"
  else
    echo "$digest  $file" | shasum -a 256 -c -
  fi
}

registry=https://registry.ollama.ai/v2/library/qwen2.5/blobs/sha256
model=183715c435899236895da3869489cc30ac241476b4971a20285b1a462818a5b4
license=832dd9e00a68dd83b3c3fb9f5588dad7dcf337a0db50f7d9483f310cd292e92e
fetch "$registry:$model" "$assets/qwen.gguf" "$model"
fetch "$registry:$license" "$assets/Qwen-LICENSE.txt" "$license"
fetch https://codeload.github.com/ggml-org/llama.cpp/tar.gz/refs/tags/b6500 \
  "$work/llama.tar.gz" f2a188b194f25178460eecda7a7619b34d0b53421588faa2e6f0287a96674f28
tar -xzf "$work/llama.tar.gz" -C "$work"
src=$work/llama.cpp-b6500
cp "$src/LICENSE" "$assets/llama.cpp-LICENSE.txt"
cat > "$assets/NOTICE.txt" <<'NOTICE'
Qwen2.5-1.5B-Instruct by the Qwen team, Apache 2.0.
Q4_K_M quantization distributed by Ollama, included unchanged.
https://ollama.com/library/qwen2.5:1.5b
llama.cpp b6500 by the ggml authors, MIT.
https://github.com/ggml-org/llama.cpp
The following components also use the MIT license in llama.cpp-LICENSE.txt:
llamafile SGEMM, Copyright 2024 Mozilla Foundation
YaRN, Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng
NOTICE

for arch in arm64 x86_64; do
  build=$work/$arch
  cmake -S "$src" -B "$build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_OSX_ARCHITECTURES="$arch" -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_METAL=OFF -DGGML_OPENMP=OFF \
    -DLLAMA_CURL=OFF -DLLAMA_BUILD_COMMON=OFF -DGGML_BLAS=OFF \
    -DGGML_ACCELERATE=OFF -DGGML_AVX2=OFF -DGGML_FMA=OFF -DGGML_F16C=OFF -DGGML_AVX=OFF
  cmake --build "$build" --target llama -j 4
  name=$arch
  if [[ "$arch" == arm64 ]]; then name=aarch64; fi
  clang++ -std=c++17 -O3 -arch "$arch" -mmacosx-version-min=11.0 \
    -I"$src/include" -I"$src/ggml/include" scripts/document-ai.cpp \
    "$build/src/libllama.a" "$build"/ggml/src/libggml*.a \
    -o "$dist/document-ai-$name-apple-darwin"
done
lipo -create "$dist/document-ai-aarch64-apple-darwin" "$dist/document-ai-x86_64-apple-darwin" \
  -output "$dist/document-ai-universal-apple-darwin"
