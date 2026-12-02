# process

Runs other programs. `process.run` and `process.output` cover the usual cases. For more,
`process.command` builds a command with arguments, a folder, an environment and input. A
command runs to the end with its output collected, or starts as a `Child` with pipes to talk
to while it runs. A pipe from one child can feed another.

A program is looked up on `PATH` unless its name holds a `/`. When the environment is changed,
the child's `PATH` is used. The functions without `_blocking` are async and return tasks that
wait on the event loop, so other tasks go on meanwhile. The `_blocking` versions are for a
`main` that is not async, tests and worker threads.

```uni
import process

fn main(): Result<void> {
    print(process.output_blocking("git", ["rev-parse", "HEAD"])?)

    const out = process.command("sh", ["-c", "echo hi; echo oops >&2; exit 3"])
        .cwd("/tmp")
        .env("LANG", "C")
        .output_blocking()?
    print("{out.status}: {out.text().trim()} / {out.error_text().trim()}")   // exit status 3: hi / oops

    const wc = process.command("wc", ["-l"]).stdin_text("a\nb\n").output_blocking()?
    print(wc.text().trim())   // 2
}
```

Piping one program into another, in async code:

```uni
async fn main(): Result<void> {
    var ls = process.command("ls", []).stdout(process.Stdio.Piped).spawn()?
    const sorted = await process.command("sort", ["-r"]).stdin_from(mut ls.stdout).output()?
    _ = await ls.wait()?
    print(sorted.text())
}
```

## Functions

| Function | |
|---|---|
| `process.run(program, args): Task<Result<i64>>`, `process.run_blocking` | Runs `program` with this program's standard input, output and error, and gives its exit status: 128 plus the signal number if a signal stopped it |
| `process.output(program, args): Task<Result<String>>`, `process.output_blocking` | Runs `program` and gives what it wrote to standard output; its standard input and error are this program's. An error if it cannot start or exits with a status other than 0 |
| `process.command(program, args): Command` | A command to set up and run |
| `process.is_timeout(e): bool` | Whether an error is a pipe read or write that ran out of time |

## Command

Each setting method gives back the command, so calls chain. Settings apply when the command
runs, and one command can run more than once, except one given a pipe with `stdin_from`.

| Method | |
|---|---|
| `cmd.arg(a)` | One more argument |
| `cmd.cwd(dir)` | The folder the program runs in |
| `cmd.env(name, value)` | Sets an environment variable. The environment starts as this program's |
| `cmd.env_remove(name)` | Leaves an environment variable out |
| `cmd.clear_env()` | Starts from an empty environment; later `env` calls add to it |
| `cmd.stdin_text(text)`, `cmd.stdin_bytes(data)` | Input for `output` and `status`. It is written while the program runs, then standard input is closed |
| `cmd.stdin(how)`, `cmd.stdout(how)`, `cmd.stderr(how)` | Where each stream goes: a `Stdio` |
| `cmd.stdin_from(mut pipe)` | Standard input from another child's pipe, such as its `stdout`. The pipe moves to the new program, and `pipe` is left closed. A pipe that is not open gives empty input |
| `cmd.output(): Task<Result<Output>>`, `cmd.output_blocking(): Result<Output>` | Runs to the end. Standard output and error are collected apart and read together, so neither fills up and stops the program. Standard input is empty unless given |
| `cmd.status(): Task<Result<Status>>`, `cmd.status_blocking(): Result<Status>` | Runs to the end with this program's standard input, output and error, or the input given |
| `cmd.spawn(): Result<Child>` | Starts the program and does not wait. Each stream is shared with this program unless set |

A stream set with `stdin`, `stdout` or `stderr` is used by every way of running. With
`status`, a stream set to `Stdio.Piped` goes nowhere, since nothing would read it. With
`output`, a stream not piped is empty in the result.

## Types

| Type | |
|---|---|
| `enum Stdio { Inherit, Piped, Null }` | Shared with this program; a pipe to this program; `/dev/null` |
| `Output { status, stdout, stderr }` | What a program that ran to the end wrote, as `List<u8>` |
| `o.text()`, `o.error_text()` | Standard output or error as text, with U+FFFD where it is not UTF-8 |
| `Status { code, signal }` | How a program ended. `code` is the exit status, or 128 plus the signal number. `signal` is 0 unless a signal stopped it. Prints as `exit status 3` or `killed by signal 9` |
| `s.is_success()` | Whether it exited with status 0 |
| `Child { pid, stdin, stdout, stderr }` | A program that was started. Its pipes are open where `Stdio.Piped` asked for them |
| `c.wait(): Task<Result<Status>>`, `c.wait_blocking()` | Waits for the program to end. Close `stdin` first if it reads its input to the end. Waiting again gives the same status |
| `c.try_wait(): Result<Status?>` | How it ended, or `None` while it runs; does not wait |
| `c.kill()` | Stops it at once with `SIGKILL`. Nothing happens if it has already ended |
| `c.signal(number)` | Sends a signal by number, such as 15 for `SIGTERM` |
| `c.output(): Task<Result<Output>>`, `c.output_blocking()` | Closes standard input, reads what is left of standard output and error, and waits |
| `Pipe` | This program's end of a pipe to a child. Copies refer to the same pipe, which is closed when the last copy is dropped |
| `p.read(max): Task<Result<List<u8>>>`, `p.read_blocking(max)` | Up to `max` bytes (64 KB if left out) as they arrive; an empty list once the child has closed its end |
| `p.read_all()`, `p.read_text()` and their `_blocking` versions | Everything until the child closes its end, usually when it exits |
| `p.write(text)`, `p.write_bytes(data)` and their `_blocking` versions | Writes to the child's standard input |
| `p.close()` | Closes this end now, for every copy. Closing `stdin` tells the child its input has ended. Unlike other `close` methods it takes `mut self`, not `own self`: a pipe is a field of its `Child`, which stays usable. Needs the child in a `var` |
| `p.is_open()` | Whether the pipe is there and not closed |
| `p.timeout_ms`, `p.with_timeout(ms)` | How long each read or write may wait; 0, the default, for no limit |

Wait for every child that was spawned, or it stays in the system's process table until this
program ends. A child's pipes are closed when the last copy of each is dropped, or by `close`;
close `stdin` before waiting for a child that reads its input to the end, since a copy that is
still held (by a task writing to it, say) keeps it open. `output` closes the pipes it used.

## Errors

Errors name the program and the reason:

- `cannot run "gti": No such file or directory`, when the program is not found, and
  `Permission denied` when it is not executable.
- `cannot run "make" in "build": No such file or directory`, when the folder is missing.
- `"sh" exited with status 4`, from `process.output` only. The other functions give the
  status instead.
- `cannot write to the process: Broken pipe`, when writing to a child that has closed its
  input or ended. It does not stop this program. `output` and `status` ignore it: the
  program simply did not read all its input.
- `cannot read from the process: timed out`, after `with_timeout`.
- `the child's standard output is not a pipe here; ask for one with Stdio.Piped`, when
  reading a pipe that was not asked for.
- `stdin_text` or `stdin_bytes` with `spawn` is an error; write to `child.stdin` instead.

## Old names

`s.success()` still works and warns (W0002), and `uni fix` writes `s.is_success()`; see
[api-guidelines.md](api-guidelines.md). `process.run` and `process.output` were `@blocking`
and are async now, as every other wait for a program is; code that is not async calls
`process.run_blocking` and `process.output_blocking`. A call left as it was is an error that
says so (E0704).
