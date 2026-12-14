#!/usr/bin/env bash
# Validate every assembled preset shader (prelude + _lib + includes) with
# glslangValidator. Usage: tools/check-shaders.sh [preset-id]
# Run from the repository root. Needs glslang-tools.
set -euo pipefail

cd "$(dirname "$0")/.."
command -v glslangValidator >/dev/null || { echo "glslangValidator not found (apt install glslang-tools)" >&2; exit 2; }

out="target/shader-check"
rm -rf "$out"
args=(--dump-shaders "$out" --presets presets)
if [[ $# -gt 0 ]]; then
    args+=(--preset "$1")
fi
# The preview tool fails when a preset does not load or nothing was dumped;
# still check whatever it wrote, then fail at the end.
status=0
if ! cargo run --quiet -p sonolux-render --example preview -- "${args[@]}"; then
    echo "FAIL presets did not load or assemble (see above)" >&2
    status=1
fi

count=0
glsl_failed=0
while IFS= read -r -d '' file; do
    count=$((count + 1))
    if ! log=$(glslangValidator "$file" 2>&1); then
        status=1
        glsl_failed=1
        echo "FAIL ${file#"$out"/}"
        echo "$log" | grep -v "^$file$" | sed 's/^/    /'
    fi
done < <(find "$out" -type f \( -name '*.vert' -o -name '*.frag' \) -print0 | sort -z)

if [[ $count -eq 0 ]]; then
    echo "FAIL no shader stages to check" >&2
    status=1
fi
if [[ $status -eq 0 ]]; then
    echo "OK: $count shader stages passed glslangValidator"
elif [[ $glsl_failed -eq 1 ]]; then
    echo "Some shaders failed. Line numbers are 'file-number:line'; the number maps to" >&2
    echo "the '#line 1 N' markers in the dumped file (0 = prelude, 1 = _lib/sonolux.glsl, 2 = pass file)." >&2
fi
exit $status
