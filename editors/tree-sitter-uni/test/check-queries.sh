#!/usr/bin/env bash
# Loads every query file of this package and of the editor folders against the
# generated grammar, and fails if one of them has a query error.
set -u
here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(cd "$here/../.." && pwd)"
ts="$here/node_modules/.bin/tree-sitter"
[ -x "$ts" ] || ts="tree-sitter"

cd "$here" || exit 2
sample="$root/examples/24_notes_service/web/api.uni"
failed=0
total=0
for q in queries/*.scm ../neovim/queries/uni/*.scm ../helix/queries/uni/*.scm ../zed/languages/uni/*.scm; do
  [ -f "$q" ] || continue
  total=$((total + 1))
  if ! err="$("$ts" query "$q" "$sample" 2>&1 >/dev/null)"; then
    failed=$((failed + 1))
    echo "FAIL $q"
    echo "$err" | grep -v -i 'warning\|init-config\|configuration file\|language grammars' | sed 's/^/    /'
  fi
done
echo "$((total - failed)) of $total query files load"
[ "$failed" -eq 0 ]
