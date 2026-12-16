# `grpc`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import grpc` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

gRPC over HTTP/2 without TLS: a client that makes unary and server-streaming calls, and a server
that answers them. This is how a program talks to a local gRPC endpoint, such as the Android
emulator's controller, with messages written and read with [`protobuf`](protobuf.md). Written
in Uni ([`compiler/std/grpc.uni`](../../compiler/std/grpc.uni)), on [`net`](net.md).

```uni
@experimental import grpc
@experimental import protobuf

const SCREEN = "/android.emulation.control.EmulatorController/streamScreenshot"

fn show(rgba: [u8]) {
    print("a frame of {rgba.len} bytes")
}

async fn main(): Result<void> {
    const token = "the emulator's token"
    var options = grpc.Options {}
    options.metadata["authorization"] = "Bearer {token}"
    const client = await grpc.connect("127.0.0.1", 8554, options)?

    var format = protobuf.Writer {}
    format.int(1, 1)
    format.uint(3, 1280)
    format.uint(4, 1280)
    const call = await client.server_stream(SCREEN, format.data)?
    while const frame = await call.next()? {
        for f in protobuf.fields(frame)? {
            if f.number == 4 {
                show(f.data)
            }
        }
    }
    return
}
```

## Calls

`grpc.connect(host, port, options): Result<Client, Status>` opens one HTTP/2 connection (`h2c`,
with prior knowledge), and every call on the `Client` shares it, many at once.

| | |
|---|---|
| `c.unary(method, request, metadata, timeout_ms): Result<List<u8>, Status>` | Sends one message and gives the one that answers it |
| `c.server_stream(method, request, metadata, timeout_ms): Result<Call, Status>` | Sends one message; the `Call` gives each message the server sends |
| `call.next(): Result<List<u8>?, Status>` | The next message, or `None` once the server ends the call with `OK` |
| `call.headers()`, `call.trailers()` | The response's headers and trailers, once they have come |
| `call.cancel()` | Ends the call from this side (`RST_STREAM` with `CANCEL`); `next` then gives `CANCELLED` |
| `c.is_open()`, `c.close()` | Whether the connection still works; `close` takes the client and ends every call on the connection with `UNAVAILABLE` (copies of a `Client` share one connection) |

The calls are async only, with no `_blocking` versions: a connection's frames are read by a
task of its own, which runs while the program awaits.

A method is named as gRPC names it, `/package.Service/Method`, and messages are bytes.
`metadata` goes with one call, after `Options.metadata`; `timeout_ms` (0 for none) is sent as
`grpc-timeout` and also ends the call here with `DEADLINE_EXCEEDED` when it passes.

`Options`:

| Field | Default | |
|---|---|---|
| `metadata` | none | Headers sent with every call, such as `authorization` |
| `window` | 16 MiB | Bytes a call may have arrived and not yet taken by `next` |
| `connection_window` | 32 MiB | The same for all the connection's calls together |
| `max_frame` | 1 MiB | The largest HTTP/2 frame the other side may send |
| `max_message` | 4 MiB | The largest message taken; a larger one ends the call with `RESOURCE_EXHAUSTED` |
| `connect_timeout_ms` | 30000 | |
| `authority` | `host:port` | The `:authority` header |

Flow control is the program's own pace: once `window` bytes have come and not been taken, the
server waits. A program that shows video frames as they come gets them no faster than it takes
them. A message larger than the window still comes whole.

## Status

A call that fails gives `Status { code, message }`, which shows as `UNAUTHENTICATED: Invalid
token`. The codes are constants, `grpc.OK` to `grpc.UNAUTHENTICATED`, and `grpc.code_name(code)`
names one. Everything that goes wrong is a status, so one `match` on the code covers it:

- the server's own `grpc-status` and `grpc-message` (percent-decoded);
- a connection that cannot be made or drops: `UNAVAILABLE`;
- a time limit that passes: `DEADLINE_EXCEEDED`;
- a reply that is not gRPC (an HTTP error, another content type): the code gRPC maps it to;
- a stream the server resets: `CANCELLED`, `UNAVAILABLE`, `RESOURCE_EXHAUSTED` or `INTERNAL`.

`grpc.is_timeout(e)` tells whether an `Error` of `listen` or `serve` is a time limit;
`grpc.status(code, message)` makes a status, and `Status.from(error)` turns any `Error` into
`UNKNOWN`, so `?` works on other errors in a handler.

## Serving

```uni,no_run
@experimental import grpc

async fn status(req: grpc.Request): Result<List<u8>, grpc.Status> {
    if req.metadata.get("authorization") != Some("Bearer secret") {
        return Err(grpc.status(grpc.UNAUTHENTICATED, "Invalid token"))
    }
    return [24, 1]
}

async fn main(): Result<void> {
    var routes = grpc.Routes {}
    routes.unary("/android.emulation.control.EmulatorController/getStatus", (req) => status(req))
    const server = grpc.listen("127.0.0.1", 0)?
    print("listening on {server.port}")
    await server.serve(routes)?
}
```

`grpc.listen(host, port): Result<Server>` listens; port 0 picks one, found in `server.port`.
`server.serve(routes)` answers until `server.stop()`. `Routes.unary(method, handler)` takes an
`fn(Request): Task<Result<List<u8>, Status>>` and `Routes.server_stream(method, handler)` an
`fn(Request, Sender): Task<Result<void, Status>>`, whose `Sender.send(message)` sends each
message. `Request { method, metadata, message }`. A method with no route answers
`UNIMPLEMENTED`.

This is what a test's fake server needs; it is not meant to face the internet.

## Tested against

Google's gRPC library (`grpcio` 1.68, the C core) both ways: this client against its server and
its client against this server, with unary and server-streaming calls, metadata, trailers,
errors with non-ASCII messages, missing methods, deadlines and messages of several MiB.

## Not yet here

TLS, calls that stream from the client (client streaming and bidirectional), compressed
messages, server push and load balancing.
