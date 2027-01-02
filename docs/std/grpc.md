# `grpc`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import grpc` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

gRPC over HTTP/2, in the clear or with TLS: a client that makes unary calls and calls that stream
from the server, from the client or both ways, and a server that answers them. This is how a
program talks to a gRPC endpoint, such as the Android emulator's controller, with messages written and read with [`protobuf`](protobuf.md). Written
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

`grpc.connect(host, port, options): Result<Client, Status>` opens one HTTP/2 connection, and
every call on the `Client` shares it, many at once. It is `h2c` (HTTP/2 in the clear, with prior
knowledge), as a local endpoint speaks, unless `Options.tls` asks for TLS; then the client
offers `h2` by ALPN, as gRPC servers on the internet need, and refuses a server that chooses
another protocol.

| | |
|---|---|
| `c.unary(method, request, metadata, timeout_ms): Result<List<u8>, Status>` | Sends one message and gives the one that answers it |
| `c.server_stream(method, request, metadata, timeout_ms): Result<Call, Status>` | Sends one message; the `Call` gives each message the server sends |
| `c.client_stream(method, metadata, timeout_ms): Result<Call, Status>` | Starts a call whose messages the `Call` sends, answered by one message |
| `c.bidi_stream(method, metadata, timeout_ms): Result<Call, Status>` | Starts a call that streams both ways |
| `call.next(): Result<List<u8>?, Status>` | The next message, or `None` once the server ends the call with `OK` |
| `call.send(message): Result<void, Status>` | Sends a message on a `client_stream` or `bidi_stream` call, once the server has room for it |
| `call.close_send(): Result<void, Status>` | Tells the server this side has sent its last message; the server's still come with `next` |
| `call.close_and_receive(): Result<List<u8>, Status>` | `close_send`, then the one message a `client_stream` call answers with |
| `call.headers()`, `call.trailers()` | The response's headers and trailers, once they have come |
| `call.cancel()` | Ends the call from this side (`RST_STREAM` with `CANCEL`); `next` then gives `CANCELLED` |
| `c.is_open()`, `c.close()` | Whether the connection still works; `close` takes the client and ends every call on the connection with `UNAVAILABLE` (copies of a `Client` share one connection) |

On a bidirectional call, `send` and `next` may run in two tasks at once, one sending while the
other takes what the server sends, or in turn in one; one task sends at a time. `send` waits
while the server has no room, and fails once the server has ended the call (whose status `next`
then gives), or with `DEADLINE_EXCEEDED` if the call's time limit passes first.

```uni,no_run
@experimental import grpc
@experimental import protobuf

const INPUT = "/android.emulation.control.EmulatorController/streamInputEvent"

/// Touches sent as they happen, on one call, rather than one call each.
async fn touches(client: grpc.Client, xs: [i64], ys: [i64]): Result<void, grpc.Status> {
    const call = await client.client_stream(INPUT)?
    for i in 0..xs.len {
        var touch = protobuf.Writer {}
        touch.int(1, xs[i])
        touch.int(2, ys[i])
        var event = protobuf.Writer {}
        event.message(1, touch.data)
        await call.send(event.data)?
    }
    _ = await call.close_and_receive()?
    return
}
```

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
| `tls` | `false` | Connect with TLS, offering HTTP/2 by ALPN |
| `verify` | `true` | With TLS, check that a trusted authority signed the server's certificate and that it is for the host; off, the connection is encrypted but the server is not proved to be who it says |
| `ca_file` | the system's | With TLS, a PEM file of the certificates to trust instead |
| `server_name` | the host | With TLS, the name the certificate must be for, also sent to the server (SNI), as when connecting to an address |

Flow control is the program's own pace: once `window` bytes have come and not been taken, the
server waits. A program that shows video frames as they come gets them no faster than it takes
them. A message larger than the window still comes whole.

### From threads

`grpc.connect_blocking(host, port, options)` opens a connection for code that is not async, such
as a thread that `spawn` starts, and each call above has a `_blocking` version for it:
`unary_blocking`, `server_stream_blocking`, `client_stream_blocking`, `bidi_stream_blocking`, and
on a `Call` `next_blocking`, `send_blocking`, `close_send_blocking`, `close_and_receive_blocking`
and `cancel_blocking`. A thread of the connection's own reads its frames, so copies of one
`Client` can make calls from several threads at once, and a stream's messages are taken where
they are used, while a window's thread does something else.

```uni,no_run
@experimental import grpc

const SCREEN = "/android.emulation.control.EmulatorController/streamScreenshot"

@blocking
fn watch(port: i64, take: fn([u8])): Result<void, grpc.Status> {
    const client = grpc.connect_blocking("127.0.0.1", port)?
    const call = client.server_stream_blocking(SCREEN, [])?
    while const frame = call.next_blocking()? {
        take(frame)
    }
    return
}
```

A client belongs to one side: one from `connect` makes its calls in async code, and one from
`connect_blocking` with the `_blocking` versions. The other kind gives `FAILED_PRECONDITION`.
`connect_blocking` has no TLS yet, and gives `UNIMPLEMENTED` when `Options.tls` asks for it.
Handlers and a server are async only.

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
`grpc.listen_tls(host, port, cert_file, key_file)` listens with TLS, from a certificate chain
and its key as PEM files, and chooses `h2` by ALPN; each connection's handshake runs in its own
task. `server.serve(routes)` answers until `server.stop()`.

| Route | Handler |
|---|---|
| `Routes.unary(method, handler)` | `fn(Request): Task<Result<List<u8>, Status>>` |
| `Routes.server_stream(method, handler)` | `fn(Request, Sender): Task<Result<void, Status>>`; `Sender.send(message)` sends each message |
| `Routes.client_stream(method, handler)` | `fn(Request, Receiver): Task<Result<List<u8>, Status>>`; `Receiver.next()` gives each of the client's messages, then `None` |
| `Routes.bidi_stream(method, handler)` | `fn(Request, Receiver, Sender): Task<Result<void, Status>>` |

`Request { method, metadata, message }`; `message` is empty for the two that stream from the
client, which start as soon as the call's headers come. `Receiver.next` fails with `CANCELLED`
once the client cancels, `UNAVAILABLE` once the connection drops, and `RESOURCE_EXHAUSTED` for a
message larger than the server takes (16 MiB); a handler that passes the status on with `?` ends
the call with it. A call the server ends while the client is still sending is reset with
`NO_ERROR` after its trailers, as HTTP/2 asks, so the client stops. A method with no route
answers `UNIMPLEMENTED`.

This is what a test's fake server needs, and with TLS it can serve other machines; it has no
limits of its own on connections or calls, so it is not yet meant to face the internet.

## Tested against

Google's gRPC library (`grpcio` 1.68, the C core) both ways: this client against its server and
its client against this server, with unary and server-streaming calls, metadata, trailers,
errors with non-ASCII messages, missing methods, deadlines and messages of several MiB.

Calls over TLS, client streaming and bidirectional calls were checked against Go's own HTTP/2
(`net/http` over TLS, with ALPN) both ways: echoes in turn, 4 to 8 MiB each way from two tasks
at once, and client streams answered with one message. They have not yet been run against
`grpcio`.

## Not yet here

Compressed messages, server push, load balancing, and client certificates (mutual TLS).
