#!/bin/sh
# Inside the container: copy the repository (mounted read-only at /repo) to /src, so that
# nothing a test writes lands in the working tree, then run cargo test with any arguments.
set -e
mkdir -p /src
tar -C /repo --exclude=./compiler/target --exclude=./compiler/fuzz/target --exclude=./.git -cf - . | tar -C /src -xf -
cd /src/compiler
exec cargo test --release --no-fail-fast "$@"
