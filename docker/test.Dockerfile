# The test suite in a Linux container, with the packages of the ubuntu-24.04 job of
# .github/workflows/ci.yml but not its database servers (those tests skip without them).
# Nothing opens a window on the machine running it. See docker/test.sh for how to run it.
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential clang curl ca-certificates git pkg-config python3 \
      gdb lldb libssl-dev libsqlite3-0 libsqlite3-dev musl-tools \
      mesa-vulkan-drivers libvulkan1 libvulkan-dev glslang-tools spirv-cross \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
# UNI_REQUIRE_GPU=1 makes the pixel tests fail rather than pass without looking, as in CI.
ENV UNI_REQUIRE_GPU=1 CARGO_TARGET_DIR=/target
COPY test-entry.sh /usr/local/bin/uni-test
ENTRYPOINT ["/usr/local/bin/uni-test"]
