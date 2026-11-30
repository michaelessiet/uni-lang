#!/usr/bin/env bash
# Cross-checks this grammar against the compiler's parser on generated programs: for each seed,
# `uni-fuzz gen SEED` writes a well-typed program (compiler/fuzz), `uni check` must accept it,
# and tree-sitter must parse it without an ERROR or MISSING node.
#
#   test/parse-generated.sh [FIRST LAST]      seeds FIRST..LAST, 0..200 by default
#
# Build the compiler and compiler/fuzz first (`cargo build --release` in each).
set -u
here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(cd "$here/../.." && pwd)"
ts="$here/node_modules/.bin/tree-sitter"
[ -x "$ts" ] || ts="tree-sitter"
fuzz="$root/compiler/fuzz/target/release/uni-fuzz"
uni="$root/compiler/target/release/uni"
first="${1:-0}"
last="${2:-200}"
work="$(mktemp -d "$root/compiler/target/tmp/parse-generated.XXXXXX")"
trap 'rm -rf "$work"' EXIT

cd "$here" || exit 2
for seed in $(seq "$first" "$((last - 1))"); do
  "$fuzz" gen "$seed" > "$work/s$seed.uni" || exit 2
done
failed=0
for seed in $(seq "$first" "$((last - 1))"); do
  if ! "$uni" check "$work/s$seed.uni" > /dev/null 2>&1; then
    echo "uni check refused seed $seed"
    failed=$((failed + 1))
  fi
done
out="$("$ts" parse -p . --quiet "$work"/*.uni 2>/dev/null | grep -E 'ERROR|MISSING')"
if [ -n "$out" ]; then
  printf '%s\n' "$out" | sed "s#^$work/##"
  failed=$((failed + $(printf '%s\n' "$out" | wc -l)))
fi
echo "$((last - first)) generated programs, $failed failures"
[ "$failed" -eq 0 ]
