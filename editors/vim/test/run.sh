#!/bin/sh
# Runs test/test.vim in Vim (or Neovim with VIM=nvim) and prints the results.
cd "$(dirname "$0")/.." || exit 1
rm -f test/results.txt
case "${VIM_BIN:-vim}" in
  *nvim*) "${VIM_BIN}" --headless -u NONE -S test/test.vim ;;
  *) "${VIM_BIN:-vim}" -Nu NONE -es -S test/test.vim ;;
esac
status=$?
grep -v '^ok ' test/results.txt 2>/dev/null
echo "$(grep -c '^ok ' test/results.txt 2>/dev/null) checks ok"
exit $status
