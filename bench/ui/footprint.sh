#!/bin/sh
# The memory of a program on macOS, each second while it runs: its footprint, and the part of it
# that is the GPU driver's ("graphics"), as `footprint` reports them. A single reading misleads:
# Metal's driver holds about 180 MB for a second after the GPU was last used, so a window that
# draws now and then alternates between two figures (docs/dogfooding-ui.md).
#
#     bench/ui/footprint.sh <program> [args...]
#
# What the program writes on standard error is shown as it comes, so phases it announces line
# up with the samples.
set -eu
[ $# -ge 1 ] || { echo "usage: $0 <program> [args...]" >&2; exit 2; }
"$@" &
pid=$!
start=$(date +%s)
while kill -0 "$pid" 2>/dev/null; do
    out=$(footprint -p "$pid" 2>/dev/null) || break
    total=$(printf '%s\n' "$out" | sed -n 's/.*Footprint: \([0-9.]* [KMG]B\).*/\1/p' | head -1)
    graphics=$(printf '%s\n' "$out" | awk '/graphics/ { print $1, $2; exit }')
    echo "$(( $(date +%s) - start ))s footprint ${total:-?} graphics ${graphics:-0 B}"
    sleep 1
done
wait "$pid" 2>/dev/null || true
