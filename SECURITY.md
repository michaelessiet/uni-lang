# Security

## Reporting a problem

Please don't open a public issue for something that could hurt people who use Uni. On this
repository's **Security** tab, choose **Report a vulnerability**. It opens a private thread with
the maintainer. If the button isn't there, open an issue that says only that you have something to
report, and nothing about what it is.

Say what an attacker controls and what they get, with the output of `uni --version`, the system, and
the smallest program or input that shows it.

Uni is experimental and has one maintainer: there is no promised time for an answer, and no bounty.
A fix is released with a note in [CHANGELOG.md](CHANGELOG.md), which names you if you want it to.

## Which versions get fixes

Until 1.0, only the newest release. Fixes go to `main` first and out with the next release, or with
a patch when they can't wait.

## What counts

Most useful:

- **Memory safety:** a program with no `unsafe`, `import c` or `extern fn` that the compiler accepts
  and that reads or writes memory it shouldn't, or races on data, in any build
  ([SPEC.md](SPEC.md) section 10).
- **Input from outside:** something a server, a client or a file can send that makes the standard
  library read or write out of bounds, run on without end, use memory without limit, or take one
  request or message for another. That covers `http`, `net` and TLS, `grpc`, the database clients,
  `json`, `toml`, `csv`, `regex`, `compress`, `image` and the other parsers.
- **Secrets:** a password or key that the library sends or prints where it shouldn't.
- **Other people's code:** a way for a package you depend on to run something on the machine that
  builds it, or for a source file to do so where it is only checked, formatted or opened in an
  editor. A program's own `[native]` flags in `uni.toml` are its author's, and not held to this.
- **The download:** a way for `install.sh` or `uni add` to install something other than what was
  released.

What is a bug rather than a hole, and welcome as an ordinary issue:

- A crash or a hang of the compiler on a file you wrote, or a panic that stops a program, such as an
  index out of bounds. In an HTTP handler it ends one request.
- Harm that a program does on purpose. `uni run` and `uni test` run code with your rights, so read a
  program you don't trust first, or run it in a container.

## Things to know

- Uni ships copies of HarfBuzz, FreeType and tree-sitter (`compiler/third_party/`), built into
  programs that use `ui`, `font`, `text` or `treesitter`. A hole found in one of them matters here
  too: report it when a fixed version is out and Uni still has the old one.
- TLS comes from the system: OpenSSL on Linux, Network.framework for clients on macOS and iOS.
- A release's archives have SHA-256 files, which `install.sh` checks. They aren't signed, so they
  show a damaged download and not a changed release.
