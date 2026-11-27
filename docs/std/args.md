# `args`: command-line arguments

`import args`

Reads a program's command-line arguments: flags (`--verbose`, `-v`), options with values
(`--out file`, `--out=file`, `-o file`, `-ofile`), positional arguments, `--` to end the
options, and commands such as `git commit`. It writes the `--help` text and says what was
wrong with a mistake.

A `Parser` describes what the program accepts. `parse` reads a list of arguments, such as
`os.args()` or a list made by a test, into `Args`, which the program asks for values by name.

```uni
import args
import os

fn main(): Result<void> {
    var p = args.parser("resize", about: "Resizes images.")
    p.flag("verbose", short: "v", help: "Say what is done")
    p.option("width", short: "w", help: "The new width", default: "800")
    p.option("format", help: "The output format", choices: ["png", "jpeg"])
    p.positional("files", help: "The images", many: true)
    const a = p.parse_or_exit(os.args())
    const width = a.int("width")? ?? 800
    for file in a.all("files") {
        if a.flag("verbose") {
            print("resizing {file} to {width}")
        }
    }
}
```

`resize --help` prints:

```
Usage: resize [options] <files>...

Resizes images.

Arguments:
  <files>...              The images

Options:
  -v, --verbose           Say what is done
  -w, --width <width>     The new width (default: 800)
      --format <format>   The output format (one of: png, jpeg)
  -h, --help              Show this help
```

and `resize --widht 3` prints this to standard error and exits with status 2:

```
error: unknown option `--widht`; did you mean `--width`?
Run `resize --help` for more.
```

## Reading arguments

- Options and flags may come before, after or between positional arguments.
- Short flags may be grouped: `-vx` is `-v -x`, and `-vo out` gives `out` to `-o`.
- After `--`, every argument is positional, even one that starts with `-`. A lone `-` is
  positional too, as is a negative number such as `-5` unless a short option is a digit.
- An option's value is the next argument, unless that starts with `--`; `--out=--x` gives
  such a value anyway.
- Given more than once, an option keeps its last value, or every value with `many: true`.
- `--help` and `-h` stop the reading and give the help of the command they follow.
- With commands, the first positional argument names the command, and the rest is read with
  the command's parser. The options of the parsers above it are still accepted after it.

## Functions

| | |
|---|---|
| `args.parser(name, about = ""): Parser` | A parser for a program or a command. `name` is shown in the help; for a program, `""` takes it from the first argument |

## `Parser`

| | |
|---|---|
| `p.flag(name, short = "", help = "")` | A flag: `--name`, and `-x` with `short: "x"` |
| `p.option(name, short = "", help = "", default = None, required = false, many = false, value_name = "", choices = [])` | An option with a value. `value_name` is shown in the help, as in `--out <file>`; `choices` lists the values allowed |
| `p.positional(name, help = "", required = true, many = false, default = None)` | A positional argument, taken in the order declared. With `many`, it takes every argument left and must be the last |
| `p.command(sub)` | Adds a command, a `Parser` of its own; commands may have commands. A parser has either commands or positional arguments |
| `p.help(): String` | The help text |
| `p.parse(argv): Result<Args>` | Reads `argv` as `os.args()` gives it: the first element, the program's name, is skipped |
| `p.parse_or_exit(argv): Args` | `parse`, for `main`: prints the help and exits with status 0 on `--help`; prints the error to standard error and exits with status 2 on a mistake |

A mistake in the description itself, such as two arguments with one name, a short name of
more than one character, or `-h`, which is taken, stops the program with a panic, since it is
a bug in the program and not in its input.

## `Args`

| | |
|---|---|
| `a.flag(name): bool` | Whether the flag was given |
| `a.count(name): i64` | How many times, as for `-vvv` |
| `a.get(name): String?` | An option's or positional argument's value: the last given, or the default |
| `a.all(name): List<String>` | Every value, for `many`; the default alone when none was given |
| `a.int(name): Result<i64?>` | The value as a whole number; `None` when there is none, an error when it is not a number |
| `a.command(): String?` | The command given, with its subcommands after it: `"commit"`, `"remote add"` |
| `a.help(): String?` | The help text, when `--help` or `-h` was given |

Asking for a name that was never declared, or for a flag with `get`, stops the program with
a panic, so that a misspelled name in the program is found the first time it runs.

## Errors

`parse` returns an error for the first mistake it finds:

```
unknown option `--verbos`; did you mean `--verbose`?
unknown option `-x`
`--level` needs a value
`--verbose` is a flag and takes no value
`--color` must be one of `auto`, `always`, `never`, not "pink"
missing required option `--level <level>`
missing argument <input>
unexpected argument `extra`
unknown command `comit`; did you mean `commit`?
expected a command: `commit`, `remote`, `log`
```
