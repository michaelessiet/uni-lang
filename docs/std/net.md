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
| `net.connect(host, port, timeout_ms = 30000): Task<Result<Conn>>` | `net.connect_blocking` | Connects to `host` (a name or an address). The name is looked up on a thread of its own, and the connection waits in the event loop. `timeout_ms` limits the whole of it: the lookup, and every address the name gives, together. The addresses are tried in turn, IPv6 and IPv4 ones alternating, and each but the last gets an equal share of the time left, at least half a second, so one that never answers does not use it all up. It is 30 seconds unless given; 0 means no limit |
| `net.connect_tls(host, port, timeout_ms = 30000): Task<Result<Conn>>` | `net.connect_tls_blocking` | Connects and starts TLS, checking the server's certificate and that it is valid for `host`, and sending `host` in the handshake (SNI). Connecting and the handshake may each take `timeout_ms` |
| `net.start_tls(conn, host, verify = true, any_host = false, ca_file = "", alpn = ""): Task<Result<Conn>>` | `net.start_tls_blocking` | TLS on a connection that is already open, as after a proxy's `CONNECT` or a database's request for TLS. With `verify` false the certificate is not checked: the connection is encrypted, but the server is not proved to be `host`. With `any_host` the certificate must be signed by a trusted one but may be for any host name. `ca_file` names a PEM file of the certificates to trust instead of the system's. `alpn` names the protocols to offer the server (ALPN), separated by commas and the one preferred first, as `"h2"` for HTTP/2; `c.alpn()` then gives the server's choice |
| `net.listen(host, port): Result<Listener>` | | Listens on `port` of `host`: `""` for every address, `"127.0.0.1"` for this computer only. Port 0 picks a free one |
| `net.listen_tls(host, port, cert_file, key_file, alpn = ""): Result<Listener>` | | The same, with TLS, given a certificate chain and its key as PEM files. `alpn` names the protocols the server speaks, separated by commas and the one preferred first: each connection takes the first of them its client offers, or none if the client offers none of them |
| `net.is_timeout(e: Error): bool` | | Whether an error is an operation that ran out of time |

## `TlsMode`

`enum TlsMode { Disable, Prefer, Require, VerifyCa, VerifyFull }` says how a client uses TLS. It is the `tls` field of every database client's `Config` (`postgres`, `mysql`, `redis`, `mongodb`), whatever their URLs call the option. `Prefer` uses TLS when the server offers it, without checking the certificate, and only PostgreSQL and MySQL can offer it; `Require` always uses TLS without checking; `VerifyCa` checks that a trusted authority signed the certificate; `VerifyFull` also checks that it is for the host. `print` shows `disable`, `prefer`, `require`, `verify-ca`, `verify-full`. `mode.is_verified()` is `start_tls`'s `verify`, and `mode == TlsMode.VerifyCa` its `any_host`.

## `Listener`

| Async | Blocking | Does |
|---|---|---|
| `l.accept(timeout_ms = 0, handshake_timeout_ms = 30000): Task<Result<Conn>>` | `l.accept_blocking(timeout_ms = 0, handshake_timeout_ms = 30000)` | The next connection; with a limit above 0, an error when none arrives in time. With TLS, the handshake may take `handshake_timeout_ms` |
| `l.accept_plain(timeout_ms = 0): Task<Result<Conn>>` | `l.accept_plain_blocking(timeout_ms = 0)` | The next connection before its TLS handshake |
| `l.handshake(conn, timeout_ms = 30000): Task<Result<Conn>>` | `l.handshake_blocking(conn, timeout_ms = 30000)` | The TLS handshake of a connection from `accept_plain`; it takes `conn`. Without TLS it gives `conn` back. A server that accepts many clients does the handshake in each connection's own task, so that a client that never finishes its handshake holds up no other |
| `l.close()` | | Stops listening now, for every copy: a waiting `accept` ends with an error. It takes `l` |
| `l.port` | | The port it listens on, a field; useful after port 0 |

## `Conn`

One end of a connection. Copies refer to the same connection.

| Async | Blocking | Does |
|---|---|---|
| `c.read(max = 65536): Task<Result<List<u8>>>` | `c.read_blocking(max)` | Up to `max` bytes as they arrive; an empty list once the other side has finished |
| `c.read_all(): Task<Result<List<u8>>>` | `c.read_all_blocking()` | Everything until the other side finishes |
| `c.read_text(): Task<Result<String>>` | `c.read_text_blocking()` | The same, as UTF-8 text |
| `c.write(text): Task<Result<void>>` | `c.write_blocking(text)` | Writes all of the text |
| `c.write_bytes(data): Task<Result<void>>` | `c.write_bytes_blocking(data)` | Writes all of the bytes |
| `c.write_parts(head, body): Task<Result<void>>` | `c.write_parts_blocking(head, body)` | Writes the text `head` and then the bytes `body` in one write, so a short message and its header cost one system call |
| `c.finish_writing()` | | Tells the other side nothing more will be written; reading still works |
| `c.is_idle(): bool` | | Whether the connection is open with nothing come on it that has not been read, found at once without waiting: what a connection kept between requests should be before another is sent on it. The other side having closed it, any bytes it sent (a TLS `close_notify` included) and errors make it `false` |
| `c.close()` | | Ends the connection now, for every copy: the other side sees the end and waiting reads finish. It takes `c` |
| `c.with_timeout(ms): Conn` | | The same connection, with a limit on each read and write |
| `c.alpn(): String` | | The protocol the TLS session agreed on with ALPN, as `"h2"`; empty without TLS, when none was offered, or when the other side chose none |
| `c.timeout_ms` | | The current limit, a field; 0 for none |

## Closing

A `Conn` or `Listener` is a handle: copies, such as the one an async function keeps of its
argument, refer to the same socket, which is freed (and its TLS state with it) when the last
copy is dropped. So a connection needs no `close` to be released; `close` ends it at once,
for every copy, which is what a peer waiting for the end needs. `close` takes the value, so
using it afterwards is a compile error (E0301); to close a connection reached through a field
or a parameter, close a copy, `self.conn.copy().close()`. `defer conn.close()` closes it as
the block ends.

Being handles that own a socket, a `Conn` and a `Listener` are moved, not copied, by `const
b = a` or by capturing them in a closure given to `spawn`; write `.copy()` for a second
handle. `start_tls` takes the plain connection and gives it back with TLS.

## TLS

On Linux, TLS uses the system's OpenSSL (libssl 1.1 or 3). It is loaded the first
time a program uses TLS, so programs build and run without it until then. Clients and servers
speak TLS 1.2 or newer, whatever the system's OpenSSL configuration allows; 1.0 and 1.1 are
refused. Certificates are checked against the system's trusted ones, or the file named by
`SSL_CERT_FILE`. Without OpenSSL, a TLS call fails with
`TLS needs OpenSSL (libssl 1.1 or 3), which was not found; ...`.

On macOS and iOS, a TLS client (`connect_tls`, `start_tls`, and so `http` over https and the
database clients) uses Apple's Network.framework, loaded the first time a program uses TLS:
TLS 1.2 or newer, certificates checked against the system's trusted ones, as Apple's other
programs check them, and those in `SSL_CERT_FILE` too. A certificate signed by one the program
gives (`ca_file`, or `SSL_CERT_FILE`), as a private authority's or a self-signed one is, is
held to what OpenSSL checks rather than to Apple's rules for public certificates (at most 825
days, for one): signed by one of them, within its dates, and for the host. A refused
certificate reads as it does with OpenSSL where the reason is one both give (`hostname
mismatch`, `certificate has expired`). A TLS server (`listen_tls`) still uses OpenSSL, found on
macOS where Homebrew or MacPorts install it (`UNI_LIBSSL` and `UNI_LIBCRYPTO` name the library
files otherwise); iOS has none, so there `listen_tls` returns an `Err`.

In an app for Android ([Android apps](../guide/building.md#android-apps)) a TLS client is Java's,
which Android keeps up to date, as an app may load no OpenSSL: TLS 1.2 or newer, certificates
checked against the system's trusted ones and for the host, or against `ca_file` alone, or also
against `SSL_CERT_FILE`, and the protocols offered with `alpn`. Each connection has a thread of
Java's that relays between the two. A refused certificate reads as it does with OpenSSL where the
reason is one both give. The app needs the `INTERNET` permission. `listen_tls` returns an `Err`
there, and so does all of TLS in a command-line program built for Android, which has no Java.

ALPN works with all three: OpenSSL offers and chooses the protocols itself, and Network.framework
offers them (`sec_protocol_options_add_tls_application_protocol`) and reports the server's
choice as it checks the certificate. The Network.framework side has been built but not yet run
on a Mac or an iPhone.

## Errors

Every operation that touches the network returns a `Result`, whose message names what
failed and the operating system's reason, as in
`cannot connect to 127.0.0.1:1: Connection refused`. An operation that runs past its time
limit fails with an error that `net.is_timeout` recognizes, such as
`cannot accept a connection: timed out`.

Connecting waits at most 30 seconds unless `timeout_ms` says otherwise, so that a host that
never answers (a firewall that drops what is sent to it) fails in time, not after the system's
own limit of about two minutes; pass 0 for no limit.

Looking up a name in code that is not async (`connect_blocking`) cannot be interrupted, so
it takes as long as the system's resolver allows (the `timeout` and `attempts` options of
`/etc/resolv.conf`) before `timeout_ms` is checked. In async code, `connect` stops waiting for
it at `timeout_ms`, or when its task is cancelled. Lookups run on a small pool of threads of
their own, at most 16 at a time, and connecting itself waits in the event loop, so neither
holds up a worker thread of `spawn`, nor file reads, nor SQLite.

Two tasks may write to one connection at once: their writes take turns, each sent whole before
the next begins, so their bytes never mix. Dropping the last copy of a `Conn` while a task
still waits to read or write on it makes that wait fail with
`... the connection was closed`, and `l.close()` makes a waiting `accept` fail with
`cannot accept a connection: the listener was closed`.
