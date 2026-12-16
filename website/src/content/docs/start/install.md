---
title: Install Uni
description: Install the uni command on Linux or macOS with the install script, a release archive, Cargo or from source.
sidebar:
  order: 2
---

Uni runs on **Linux and macOS, on x86_64 and arm64**. Windows is not supported yet; on
Windows, use WSL.

You do not need to install anything to try Uni: every example on this site, and the
[playground](/playground/), runs in your browser.

## With the install script

The script puts `uni` in `~/.uni/bin`, checks the download against its SHA-256 and prints the
line to add to your `PATH`.

```sh
curl -fsSL https://raw.githubusercontent.com/michaelessiet/uni-lang/main/install.sh | sh
```

`UNI_VERSION=0.1.0` picks a version and `UNI_INSTALL_DIR` another folder.

## From a release archive

Download `uni-<version>-<target>.tar.gz` from the
[releases page](https://github.com/michaelessiet/uni-lang/releases), for `linux-x86_64`,
`linux-aarch64`, `macos-arm64` or `macos-x86_64`. Each has a `.sha256` file. The archive holds
one executable, `uni`; the standard library and the C runtime are built into it.

## With Cargo

With Rust 1.82 or later:

```sh
cargo install --git https://github.com/michaelessiet/uni-lang uni
```

## From source

```sh
git clone https://github.com/michaelessiet/uni-lang && cd uni-lang/compiler
cargo build --release          # compiler/target/release/uni
```

## What `uni` needs

- **A C compiler**, always, since Uni compiles to C: `clang`, `cc` or `gcc`, whichever is
  found first, or the one in `$UNI_CC`. On macOS run `xcode-select --install`; on Linux,
  install `clang` or `gcc` with your package manager.
- **clang** for programs that import C headers (`import c "header.h"`).
- **OpenSSL** (libssl 1.1 or 3) for TLS in `net` and `http`. It is loaded only when a program
  first uses TLS.
- **git** for packages, and **lldb** or **gdb** for debugging with `uni build -g`.

## Check it works

```sh
uni new hello
uni run hello
```

```
created hello: run it with `uni run hello`
hello from hello
```

## Editor support

Uni has a language server (`uni lsp`) and highlighting for VS Code, Zed, Neovim, Helix and
more. See [editors](/guides/editors/).

## Uninstall

Delete `~/.uni`. It holds the installed `uni`, the build cache and downloaded packages.
