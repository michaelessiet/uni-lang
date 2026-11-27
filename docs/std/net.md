# `net`

TCP connections and servers, with TLS. Written in Uni
([`compiler/std/net.uni`](../../compiler/std/net.uni)) over the runtime's sockets. In async
code each operation is a task that waits on the event loop, so one thread serves many
connections; each has a `_blocking` version for code that is not async. For HTTP, use
[`http`](http.md), which is built on this.

```uni
import net

// Answers one connection: reads what the client sends and writes it back in capitals.
async fn echo_once(l: net.Listener): Result<void> {
    const conn = await l.accept(5000)?
    defer conn.close()
    const text = await conn.read_text()?
    await conn.write(text.to_upper())?
}

async fn main(): Result<void> {
    const l = net.listen("127.0.0.1", 0)?       // port 0 picks a free port
    defer l.close()
    const server = echo_once(l)

    const conn = (await net.connect("127.0.0.1", l.port, 5000)?).with_timeout(5000)
    defer conn.close()
    await conn.write("hello")?
    conn.finish_writing()                      // the server's read_text sees the end
    print(await conn.read_text()?)
    await server?
}
```

```
HELLO
```

The same with the blocking versions, in a `main` that is not async:

```uni
import net

fn main(): Result<void> {
    const l = net.listen("127.0.0.1", 0)?
    defer l.close()
    const port = l.port
    const client = spawn(() => fetch(port))
    const conn = l.accept_blocking(5000)?
    const request = conn.read_blocking(1024)?
    print("server got {request.len} bytes")
    conn.write_blocking("HTTP/1.0 200 OK\r\n\r\nhi")?
    conn.close()
    print(client.wait()?)
}

@blocking
fn fetch(port: i64): Result<String> {
    const conn = net.connect_blocking("127.0.0.1", port, 5000)?
    defer conn.close()
    conn.write_blocking("GET / HTTP/1.0\r\n\r\n")?
    return conn.read_text_blocking()
}
```

## Functions

| Async | Blocking | Does |
|---|---|---|
| `net.connect(host, port, timeout_ms = 0): Task<Result<Conn>>` | `net.connect_blocking` | Connects to `host` (a name or an address). The name is looked up on a worker thread |
| `net.connect_tls(host, port, timeout_ms = 0): Task<Result<Conn>>` | `net.connect_tls_blocking` | Connects and starts TLS, checking the server's certificate and that it is valid for `host` |
| `net.start_tls(conn, host, verify = Verify.Host, ca_file = ""): Task<Result<Conn>>` | `net.start_tls_blocking` | TLS on a connection that is already open, as after a proxy's `CONNECT` or a database's request for TLS. `verify` and `ca_file` are below |
| `net.listen(host, port): Result<Listener>` | | Listens on `port` of `host`: `""` for every address, `"127.0.0.1"` for this computer only. Port 0 picks a free one |
| `net.listen_tls(host, port, cert_file, key_file): Result<Listener>` | | The same, with TLS, given a certificate chain and its key as PEM files |
| `net.is_timeout(e: Error): bool` | | Whether an error is an operation that ran out of time |

## `Listener`

| Async | Blocking | Does |
|---|---|---|
| `l.accept(timeout_ms = 0): Task<Result<Conn>>` | `l.accept_blocking(timeout_ms = 0)` | The next connection; with a limit above 0, an error when none arrives in time |
| `l.close()` | | Stops listening |
| `l.port` | | The port it listens on, a field; useful after port 0 |

## `Conn`

One end of a connection. Copies refer to the same connection. Close it when done.

| Async | Blocking | Does |
|---|---|---|
| `c.read(max = 65536): Task<Result<List<u8>>>` | `c.read_blocking(max)` | Up to `max` bytes as they arrive; an empty list once the other side has finished |
| `c.read_all(): Task<Result<List<u8>>>` | `c.read_all_blocking()` | Everything until the other side finishes |
| `c.read_text(): Task<Result<String>>` | `c.read_text_blocking()` | The same, as UTF-8 text |
| `c.write(text): Task<Result<void>>` | `c.write_blocking(text)` | Writes all of the text |
| `c.write_bytes(data): Task<Result<void>>` | `c.write_bytes_blocking(data)` | Writes all of the bytes |
| `c.finish_writing()` | | Tells the other side nothing more will be written; reading still works |
| `c.close()` | | Closes the connection |
| `c.with_timeout(ms): Conn` | | The same connection, with a limit on each read and write |
| `c.timeout_ms` | | The current limit, a field; 0 for none |

## TLS

TLS uses the system's OpenSSL (libssl 1.1 or 3). It is loaded the first time a program uses
TLS, so programs build and run without it until then. Certificates are checked against the
system's trusted ones, or the file named by `SSL_CERT_FILE`. On macOS, OpenSSL is found
where Homebrew or MacPorts install it; `UNI_LIBSSL` and `UNI_LIBCRYPTO` name the library
files otherwise. Without it, a TLS call fails with
`TLS needs OpenSSL (libssl 1.1 or 3), which was not found; ...`.

`net.start_tls` checks as much of the server's certificate as `verify` says:
`Verify.Host`, the default, as `connect_tls` does; `Verify.Chain`, that a trusted certificate
signed it, for any host name; `Verify.Off`, nothing, for database servers that make their own
certificates, where the connection is private but a machine in between could pretend to be the
server. `ca_file` names a PEM file of the certificates to trust instead of the system's.

## Errors

Every operation that touches the network returns a `Result`, whose message names what
failed and the operating system's reason, as in
`cannot connect to 127.0.0.1:1: Connection refused`. An operation that runs past its time
limit fails with an error that `net.is_timeout` recognizes, such as
`cannot accept a connection: timed out`.
