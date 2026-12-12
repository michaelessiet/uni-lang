# `signal`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. How listeners are made and closed may change as the runtime gains other ways
> to wait. Importing it warns (W0003) unless the import is written `@experimental import
> signal` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Signals from the operating system, such as `SIGINT` from Ctrl-C and `SIGTERM` from a service
manager or `docker stop`, for a program that stops cleanly. Written in Uni
([`compiler/std/signal.uni`](../../compiler/std/signal.uni)), over a small part of the runtime.

```uni
import http
@experimental import signal

async fn hello(req: http.Request): http.Response {
    return http.text(200, "hello")
}

async fn main(): Result<void> {
    const stop = signal.shutdown()?        // SIGINT and SIGTERM
    var r = http.Router {}
    r.get("/", hello)
    const server = http.listen(8080)?
    const serving = server.serve(r)
    const sig = await stop.receive()?
    print("got {sig}, finishing the requests in progress")
    server.stop()
    await serving?
}
```

```
$ uni run server.uni
^Cgot SIGINT, finishing the requests in progress
```

## How it works

`listen` catches the signals it is given. While a listener holds a signal, the signal no
longer ends the program; it is queued for the listener instead, and taken with `receive` (in async
code, where it waits in the event loop beside the other tasks), `receive_blocking` (on a thread) or
`try_receive` (without waiting). When the last listener for a signal is closed or dropped, the
signal does what it does by default again. Several listeners may hold the same signal; each
gets it.

## Functions

| Function | Does |
|---|---|
| `signal.listen(signals: [Signal]): Result<Listener>` | Catches the signals from now on |
| `signal.shutdown(): Result<Listener>` | `listen([Signal.Interrupt, Signal.Terminate])` |
| `signal.ignore(s)` | Makes the program ignore a signal, as `nohup` does for `SIGHUP` |
| `signal.reset(s)` | Gives a signal its default action back |
| `signal.raise(s): Result<void>` | Sends a signal to this program |
| `signal.send(pid, s): Result<void>` | Sends a signal to another process |
| `signal.pid(): i64` | This program's process ID |

`ignore` and `reset` leave alone a signal a listener holds.

## `Signal`

`Interrupt` (`SIGINT`), `Terminate` (`SIGTERM`), `Hangup` (`SIGHUP`), `Quit` (`SIGQUIT`),
`User1` (`SIGUSR1`), `User2` (`SIGUSR2`), `WindowChange` (`SIGWINCH`) and `Alarm` (`SIGALRM`).
A `Signal` prints as its system name, and `s.number()` gives this system's number for it (15 for
`SIGTERM`; `SIGUSR1` is 10 on Linux and 30 on macOS). `SIGKILL` and `SIGSTOP` cannot be caught,
and `SIGCHLD` and `SIGPIPE` are left to the runtime, which uses them for `process` and sockets.

## `Listener`

A handle: copies refer to the same listener.

| Method | |
|---|---|
| `l.receive(): Task<Result<Signal>>` | Waits for the next signal, in async code |
| `l.receive_blocking(): Result<Signal>` | The same, on this thread. `@blocking` |
| `l.try_receive(): Signal?` | A signal that has arrived, without waiting |
| `l.close()` | Stops listening, for every copy. It takes `l` |

A signal that arrives again before it is taken may be counted once.

## Errors

`listen` fails when the system has no descriptors left, or more than 16 listeners hold one
signal. `receive` fails once the listener is closed, and a `receive` or `receive_blocking`
that is waiting when another thread closes it ends with that error. `send` fails with the
system's reason, as
`cannot signal process 4242: No such process`.

## Old names

`l.next()`, `next_blocking()` and `try_next()` still work and warn (W0002), and `uni fix`
writes `receive`, `receive_blocking` and `try_receive`, the names channels, WebSockets,
PostgreSQL notifications and Redis subscribers use for messages that arrive
([api-guidelines.md](api-guidelines.md)). `l.close()` takes the listener now, as `close` does
everywhere; it still closes it for every copy.
