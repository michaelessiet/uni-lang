#!/usr/bin/env bash
# Parses every .uni file of the repository's examples, standard library,
# compiler tests and the interface proposal's examples, and fails if any of
# them has an ERROR or MISSING node.
set -u
here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(cd "$here/../.." && pwd)"
ts="$here/node_modules/.bin/tree-sitter"
[ -x "$ts" ] || ts="tree-sitter"

cd "$here" || exit 2
files=()
while IFS= read -r f; do files+=("$f"); done < <(
  find "$root/examples" "$root/compiler/std" "$root/compiler/tests/programs" "$root/docs/proposals/ui" -name '*.uni' \
    -not -path "$root/examples/errors/*" -not -path "$root/examples/draft/*" | sort
  # The conformance suite's programs; a file with a `.expected` is meant not to compile.
  find "$root/compiler/tests/conformance" -name '*.uni' | sort | while IFS= read -r f; do
    [ -e "${f%.uni}.expected" ] || printf '%s\n' "$f"
  done
)

# `--quiet` prints one line for each file that has an ERROR or MISSING node.
out="$("$ts" parse --quiet "${files[@]}" 2>/dev/null)"
status=$?
failed=0
if [ -n "$out" ]; then
  failed=$(printf '%s\n' "$out" | wc -l | tr -d ' ')
  printf '%s\n' "$out" | sed "s#^$root/##"
elif [ "$status" -ne 0 ]; then
  echo "tree-sitter parse failed with status $status" >&2
  "$ts" parse --quiet "${files[@]}" >/dev/null
  exit 2
fi

total=${#files[@]}
echo "$((total - failed)) of $total files parse without errors"
[ "$failed" -eq 0 ]
