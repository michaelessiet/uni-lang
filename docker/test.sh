#!/bin/sh
# Runs the test suite in a Linux container rather than on this machine. On a Mac the suite
# opens real AppKit and Metal windows (tests/objc), which can take the display over; in the
# container those programs only check that the Objective-C runtime is missing.
#
#   docker/test.sh                      # everything
#   docker/test.sh --test examples      # one file of tests, or any other cargo test arguments
#
# The Linux build is kept in the volume `uni-target` between runs. UNI_TEST_CPUS (10 by
# default) bounds the cores it takes. The debugger tests need ptrace, hence the two options.
set -e
cd "$(dirname "$0")/.."
docker build -q -t uni-test -f docker/test.Dockerfile docker >/dev/null
exec docker run --rm --cpus "${UNI_TEST_CPUS:-10}" \
    --cap-add SYS_PTRACE --security-opt seccomp=unconfined \
    -v "$PWD":/repo:ro -v uni-target:/target -v uni-cargo-registry:/opt/cargo/registry \
    uni-test "$@"
