# `io`

Standard input and output, beyond what `print` and `eprint` do. Built into the compiler.

```uni
import io

// Numbers each line of standard input.
fn main() {
    var n = 0
    while const line = io.read_line() {
        n += 1
        io.write("{n:>4}  ")
        print(line)
    }
    io.ewrite("{n} lines\n")
    io.flush()
}
```

```
$ printf 'one\ntwo\n' | uni run number.uni
   1  one
   2  two
2 lines
```

## Functions

| Function | Does |
|---|---|
| `io.read_line(): String?` | The next line of standard input, without its `\n` or `\r\n`; `None` at the end. `@blocking` |
| `io.read_all(): String` | The rest of standard input. `@blocking` |

Input that is not UTF-8 is read with U+FFFD in place of each byte sequence that is not, as
`String.from_utf8_lossy` does, so that a `String` is always valid text. Read a file with
[`file`](file.md) or `fs.read_bytes` for the bytes as they are.
| `io.write(text: str)` | Writes text to standard output, with no newline |
| `io.ewrite(text: str)` | Writes text to standard error, with no newline |
| `io.flush()` | Writes out what standard output has buffered, as before a prompt |

`print(value)` and `eprint(value)` are in the prelude and add a newline. Standard output
is buffered, as in C. `read_line` and `read_all` flush it before they wait, so a prompt
written with `io.write` shows up first; elsewhere, `io.flush()` sends it.

## Blocking

`read_line` and `read_all` wait for input, so a function that calls them must be marked
`@blocking`, and an async function cannot call them. `main` and `test` blocks may.

## Errors

None of these return a `Result`. A read error ends the input, as the end of the file does.

Standard output that cannot be written is not ignored. When its reader has gone, as with
`uni run list.uni | head -1`, the program ends at once, quietly, killed by `SIGPIPE` as other
command-line tools are (a shell reports status 141). Any other failure, such as a full disk,
is reported when the program ends, `error: cannot write to standard output: No space left on
device`, and the program exits with status 1 rather than 0.

Only standard output ends the program so. A write to any other pipe or socket whose reader has
gone, a [`file`](file.md) opened on a named pipe or a child's input, is an error that the
write returns: `Broken pipe`.
