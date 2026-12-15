#!/usr/bin/env bash
set -euo pipefail
app=${1:?Pass the path to the macOS app}
assets="$app/Contents/Resources/ai"
codesign --verify --deep --strict "$app"
for file in NOTICE.txt llama.cpp-LICENSE.txt Qwen-LICENSE.txt qwen.gguf; do
  test -s "$assets/$file" || { echo "Missing $file" >&2; exit 1; }
done
answer=$("$app/Contents/MacOS/document-ai" "$assets/qwen.gguf" <<'PROMPT'
<|im_start|>system
Answer with the project name only.<|im_end|>
<|im_start|>user
The project name is Sunflower. What is the project name?<|im_end|>
<|im_start|>assistant
PROMPT
)
grep -iq sunflower <<< "$answer"
echo "Bundled AI answered the sample question."
