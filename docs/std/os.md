# `os`

The program's arguments and environment, and leaving early. Built into the compiler.

```uni
import os

fn main(): Result<void> {
    const args = os.args()
    if args.len < 2 {
        eprint("usage: greet NAME")
        os.exit(2)
    }
    print("hello, {args[1]}")
    print("HOME is set: {os.env("HOME") != None}")
    print("UNI_EXAMPLE: {os.env("UNI_EXAMPLE") ?? "(not set)"}")
    print("in a directory: {os.cwd()?.starts_with("/")}")
    print("held memory: {os.peak_memory() > 0}")
}
```

```
$ uni run greet.uni Ada
hello, Ada
HOME is set: true
UNI_EXAMPLE: (not set)
in a directory: true
held memory: true
```

## Functions

| Function | Does |
|---|---|
| `os.args(): [str]` | The command-line arguments; the first is the program's name |
| `os.env(name: str): String?` | An environment variable, or `None` when it is not set |
| `os.cwd(): Result<String>` | The current directory |
| `os.home(): Result<String>` | The user's home folder, `HOME`; in an iOS app, the app's own container |
| `os.caches(): Result<String>` | The folder for files the program can make again, which the system may clear: `Library/Caches` in the home folder on macOS and iOS, `XDG_CACHE_HOME` or `~/.cache` elsewhere |
| `os.documents(): Result<String>` | The folder for the user's documents: `Documents` in the home folder (on iOS, what the Files app shows when the app shares it), or `XDG_DOCUMENTS_DIR` on Linux |
| `os.peak_memory(): i64` | The most memory the program has held at once, in bytes |
| `os.TARGET: str` | The system the program is built for: `windows`, `linux`, `macos`, `ios` or `android` ([`@target`](../../SPEC.md#122-code-for-some-systems)) |
| `os.exit(code: i64)` | Ends the program at once with `code` (0 to 255), after writing out buffered output |

Arguments, variables and the folder name come from the system as bytes, usually UTF-8. Where
they are not, the `String` has U+FFFD in place of each byte sequence that is not, as
`String.from_utf8_lossy` does: a file name given as an argument in another encoding can be
printed, but no longer names the file.

`os.exit` does not return, so it can end a branch that would otherwise need a value.
Values are not dropped and `defer` does not run; return from `main` instead when cleanup
matters. A `main` that returns an error exits with status 1.

For parsing options such as `--verbose` or `-o FILE`, see [`args`](args.md) **(new)**.

## Errors

`os.cwd` fails as `cannot read the current directory: <reason>`, as when the directory was
removed, and `os.home`, `os.caches` and `os.documents` as `cannot find the home folder: HOME is
not set` (or the caches or documents folder). Those three name a folder and do not make it: on
macOS and iOS it is always there, and elsewhere `fs.create_dir` makes it. None of these functions block.
