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

What a program writes while it runs, a line at a time:

```uni,no_run
import process

async fn main(): Result<void> {
    const build = process.command("make", []).stdout(process.Stdio.Piped).spawn()?
    const lines = build.stdout.lines()
    while const line = await lines.next()? {
        print("make: {line}")
    }
    print(await build.wait()?)
}
```

Stopping a program with everything it started, such as a build that runs compilers, or `git`
running `ssh`: the program leads a process group of its own, and `terminate` stops the group.

```uni,no_run
import process

async fn main(): Result<void> {
    const build = process.command("make", ["-j8"]).new_process_group().spawn()?
    // ... the user cancels:
    const st = await build.terminate(2000)?   // SIGTERM to the group, SIGKILL after 2 s
    print(st)   // killed by signal 15
}
```

## Functions

| Function | |
|---|---|
| `process.run(program, args): Task<Result<i64>>`, `process.run_blocking` | Runs `program` with this program's standard input, output and error, and gives its exit status: 128 plus the signal number if a signal stopped it |
| `process.output(program, args): Task<Result<String>>`, `process.output_blocking` | Runs `program` and gives what it wrote to standard output, with U+FFFD where it is not UTF-8; its standard input and error are this program's. An error if it cannot start or exits with a status other than 0 |
| `process.command(program, args): Command` | A command to set up and run |
| `process.is_timeout(e): bool` | Whether an error is a pipe read or write that ran out of time |

## Command

Each setting method gives back the command, so calls chain. Settings apply when the command
runs, and one command can run more than once, except one given a pipe with `stdin_from`: the
pipe goes to the first program run, and running the command again is an error.

| Method | |
|---|---|
| `cmd.arg(a)` | One more argument |
| `cmd.cwd(dir)` | The folder the program runs in |
| `cmd.env(name, value)` | Sets an environment variable. The environment starts as this program's |
| `cmd.env_remove(name)` | Leaves an environment variable out |
| `cmd.clear_env()` | Starts from an empty environment; later `env` calls add to it |
| `cmd.stdin_text(text)`, `cmd.stdin_bytes(data)` | Input for `output` and `status`. It is written while the program runs, then standard input is closed |
| `cmd.stdin(how)`, `cmd.stdout(how)`, `cmd.stderr(how)` | Where each stream goes: a `Stdio` |
| `cmd.stderr_to_stdout()` | Standard error goes where standard output does, as `2>&1` in a shell: `output` gives both as `stdout`, in the order they were written, and `stderr` empty |
| `cmd.stdin_from(mut pipe)` | Standard input from another child's pipe, such as its `stdout`. The pipe moves to the command, then to its program when it starts, and `pipe` is left closed. A pipe that is not open gives empty input. A command dropped without running closes the pipe |
| `cmd.timeout_ms(ms, keep_output = false)` | A time limit for `output` and `status` and their `_blocking` versions; 0, the default, for none. A program still running when it runs out is killed, with its group if it leads one, and waited for; the call fails with `cannot run "<program>": timed out`, which `process.is_timeout` recognizes. With `keep_output`, `output` gives what the program wrote until then instead, with `timed_out` set; `status` still fails |
| `cmd.new_process_group()` | Starts the program in a new process group that it leads (`setpgid`). A signal to the group reaches the program and every program it starts, unless one of them makes a group of its own. Signals to this program's group, such as Ctrl-C at a terminal, no longer reach it |
| `cmd.new_session()` | Starts the program in a new session that it leads (`setsid`): a new process group with no controlling terminal, for programs that must outlive this program's terminal and for terminals of their own |
| `cmd.output(): Task<Result<Output>>`, `cmd.output_blocking(): Result<Output>` | Runs to the end. Standard output and error are collected apart and read together, so neither fills up and stops the program. Standard input is empty unless given |
| `cmd.status(): Task<Result<Status>>`, `cmd.status_blocking(): Result<Status>` | Runs to the end with this program's standard input, output and error, or the input given |
| `cmd.spawn(): Result<Child>` | Starts the program and does not wait. Each stream is shared with this program unless set |

A stream set with `stdin`, `stdout` or `stderr` is used by every way of running. With
`status`, a stream set to `Stdio.Piped` goes nowhere, since nothing would read it. With
`output`, a stream not piped is empty in the result.

`output` and `status` leave nothing running. When the task running one is cancelled (a
`select` took another arm, say), the program is killed with `SIGKILL`, its whole group if it
leads one, and waited for, so that it is neither left running nor left in the process table.
A program started with `spawn` is the caller's: it runs until it ends or is stopped.

## Types

| Type | |
|---|---|
| `enum Stdio { Inherit, Piped, Null }` | Shared with this program; a pipe to this program; `/dev/null` |
| `Output { status, stdout, stderr, timed_out }` | What a program that ran to the end wrote, as `List<u8>`. With `timeout_ms(ms, keep_output: true)`, `timed_out` says that the time ran out and this is what it wrote until then. `status` is how the program itself ended: `killed by signal 9`, or its own exit status when it had ended and only something it left running held its output open |
| `o.text()`, `o.error_text()` | Standard output or error as text, with U+FFFD where it is not UTF-8 |
| `Status { code, signal }` | How a program ended. `code` is the exit status, or 128 plus the signal number. `signal` is 0 unless a signal stopped it. Prints as `exit status 3` or `killed by signal 9` |
| `s.is_success()` | Whether it exited with status 0 |
| `Child { pid, stdin, stdout, stderr }` | A program that was started. Its pipes are open where `Stdio.Piped` asked for them |
| `c.wait(): Task<Result<Status>>`, `c.wait_blocking()` | Waits for the program to end. Close `stdin` first if it reads its input to the end. Waiting again gives the same status |
| `c.try_wait(): Result<Status?>` | How it ended, or `None` while it runs; does not wait |
| `c.kill()` | Stops it at once with `SIGKILL`. Nothing happens if it has already ended |
| `c.signal(number)` | Sends a signal by number, such as 15 for `SIGTERM` |
| `c.output(): Task<Result<Output>>`, `c.output_blocking()` | Closes standard input, reads what is left of standard output and error, and waits |
| `c.is_group_leader(): bool` | Whether it was started with `new_process_group` or `new_session`. The group's number is the child's `pid` |
| `c.signal_group(number)`, `c.kill_group()` | Sends a signal to the whole process group the child leads, even after the child itself has ended and been waited for, so that programs it started and left running are reached. A group with no member left is not an error. An error for a child that does not lead a group: signalling its group would signal this program's own |
| `c.is_group_alive(): bool` | Whether any process of the group is left. On Linux a member that has ended counts until its parent waits for it (in a container whose first process is slow to wait for orphans, that can be a while) |
| `c.terminate(grace_ms): Task<Result<Status>>`, `c.terminate_blocking(grace_ms)` | Stops the child and waits for it: `SIGTERM`, and `SIGKILL` for whatever has not ended `grace_ms` later (2000 if left out). For a group leader the signals go to the whole group, and the rest of the group gets what is left of the grace period after the child ends; when it returns nothing of the group runs. A child that has ended already is not signalled, though its group is. Gives how the child ended: `killed by signal 15` for one that stopped when asked |
| `Pipe` | This program's end of a pipe to a child. Copies refer to the same pipe, which is closed when the last copy is dropped |
| `p.read(max): Task<Result<List<u8>>>`, `p.read_blocking(max)` | Up to `max` bytes (64 KB if left out) as they arrive; an empty list once the child has closed its end |
| `p.read_all()`, `p.read_text()` and their `_blocking` versions | Everything until the child closes its end, usually when it exits |
| `p.lines(): Lines` | The lines that come from the pipe, one at a time as they arrive. It reads ahead, so read the pipe through it alone from then on |
| `lines.next(): Task<Result<String?>>`, `lines.next_blocking()` | The next line, without its `\n` or `\r\n`, once all of it has come; `None` once the child has closed its end. A last line without a line break counts. U+FFFD where it is not UTF-8. A time limit that ran out loses nothing: the next call goes on waiting for the same line |
| `p.write(text)`, `p.write_bytes(data)` and their `_blocking` versions | Writes to the child's standard input |
| `p.close()` | Closes this end now, for every copy. Closing `stdin` tells the child its input has ended. Unlike other `close` methods it takes `mut self`, not `own self`: a pipe is a field of its `Child`, which stays usable. Needs the child in a `var` |
| `p.is_open()` | Whether the pipe is there and not closed |
| `p.timeout_ms`, `p.with_timeout(ms)` | How long each read or write may wait; 0, the default, for no limit |

`read` gives bytes, which may end inside a character: `String.from_utf8_lossy` of each piece
would break it in two. For text without lines, such as a progress bar's, give the pieces to an
[`encoding.utf8_decoder()`](encoding.md#text-in-pieces).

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
- `cannot read from the process: timed out`, after `with_timeout`, and `cannot run "make":
  timed out`, after `cmd.timeout_ms`.
- `cannot run "echo": an argument holds a zero byte`, and the same for the program's name,
  its folder or an environment variable: the system would take the text only up to that byte.
- `cannot run "sort": its input, the pipe given to stdin_from, went to the program when the
  command first ran`, when a command given a pipe runs a second time.
- `the child's standard output is not a pipe here; ask for one with Stdio.Piped`, when
  reading a pipe that was not asked for.
- `stdin_text` or `stdin_bytes` with `spawn` is an error; write to `child.stdin` instead.
- `process 4242 does not lead a process group of its own; start it with new_process_group or
  new_session`, from `signal_group` and `kill_group`.
- `cannot run "sh" in a new process group: ...`, should `setpgid` or `setsid` fail in the child.

Process groups work the same on Linux and macOS. On macOS a group whose members have all ended
but have not been waited for answers as gone.

## Old names

`s.success()` still works and warns (W0002), and `uni fix` writes `s.is_success()`; see
[api-guidelines.md](api-guidelines.md). `process.run` and `process.output` were `@blocking`
and are async now, as every other wait for a program is; code that is not async calls
`process.run_blocking` and `process.output_blocking`. A call left as it was is an error that
says so (E0704).
