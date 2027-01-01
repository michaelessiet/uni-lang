# `http`

HTTP/1.1 servers and clients, over TCP and over TLS for `https`, and WebSockets. Written in
Uni ([`compiler/std/http.uni`](../../compiler/std/http.uni)) on [`net`](net.md).

The server answers each connection in a task of its own, keeps connections alive between
requests, limits sizes and times, and routes requests to async handlers through a `Router`
with path parameters, middleware, static files, CORS and WebSockets. The client reuses
connections, follows redirects, goes through proxies and has time and size limits. Header
names are kept in lower case. [Running in production](#running-in-production) lists the
limits that matter.

```uni
import http
import json

async fn hello(req: http.Request): http.Response {
    const name = req.query("name") ?? "world"
    return http.text(200, "hello, {name}")
}

async fn user(req: http.Request): http.Response {
    var v = json.object()
    v.set("id", json.text(req.param("id") ?? "?"))
    return http.json(200, v)
}

async fn logged(req: http.Request, next: http.Next): http.Response {
    const res = await next.run(req)
    print("{req.method} {req.target} {res.status}")
    return res
}

async fn main(): Result<void> {
    var r = http.Router {}
    r.use(logged)
    r.get("/hello", hello)
    r.get("/users/:id", user)
    const server = http.listen(0, http.Config { max_body: 1048576 })?   // port 0: any free port
    const serving = server.serve(r)

    const base = "http://127.0.0.1:{server.port()}"
    const a = await http.get("{base}/hello?name=Ada")?
    print("{a.status} {a.text()}")
    const b = await http.get("{base}/users/7")?
    print(b.json()?.get("id"))
    const c = await http.get("{base}/nowhere")?
    print(c.status)

    server.stop()
    await serving?
}
```

```
GET /hello?name=Ada 200
200 hello, Ada
GET /users/7 200
"7"
GET /nowhere 404
404
```

A real server listens on a fixed port and serves until it is stopped:
`const server = http.listen(8080)?`, then `await server.serve(r)?`. [`examples/24_notes_service`](../../examples/24_notes_service)
is a complete one, with sessions, a JSON API, WebSockets and static files.

## Servers

Handlers are async functions, or closures that start a task:
`type Handler = fn(Request): Task<Response>`. A handler reaches the program's state through
the closure, as in `r.get("/notes", (req) => list_notes(req, app))`, since there are no
mutable globals. Shared state that handlers change belongs in a `Mutex`, or in `shared mut`
built with `uni build --release --checked` (see [the guide](../guide/getting-started.md#9-shared-data)).

| Function | Does |
|---|---|
| `http.listen(port, config = Config {}, host = ""): Result<Server>` | Listens on `port` of every address, or of `host` alone (`"127.0.0.1"` for a server only this computer may reach); port 0 picks a free one |
| `http.listen_tls(port, cert_file, key_file, config = Config {}, host = ""): Result<Server>` | The same with TLS, given PEM files |

### `Server`

| Method | Does |
|---|---|
| `s.serve(own router): Task<Result<void>>` | Routes every connection, each in a task of its own, until `s.stop()`; then it shuts down gracefully (below) and returns |
| `s.run(own handler): Task<Result<void>>` | The same with one handler for every request |
| `s.stop()` | Stops accepting connections and starts the graceful shutdown |
| `s.port(): i64` | The port it listens on |
| `s.handle_one(own handler): Task<Result<void>>` | Waits for one connection, answers its requests, and returns when it closes |
| `s.handle_one_blocking(handler: fn(Request): Response)`, `s.run_blocking(handler)` | One connection, or every connection until `stop`, on this thread with a handler that is not async |
| `s.close()` | Closes the listening socket at once, for every copy of the server; it takes `s`. Without it, the socket closes when the last copy is dropped |

### `Config`

Every limit has a default meant for a server open to the internet. Sizes are in bytes, times
in milliseconds; a time of 0 turns that limit off.

| Field | Default | |
|---|---|---|
| `max_body` | 10 MiB | The largest request body; larger ones get 413 before the body is read |
| `max_header` | 64 KiB | The largest request line and headers together; larger ones get 431 |
| `max_request_line` | 8 KiB | The longest request line; longer ones get 414 |
| `max_headers` | 100 | The most header lines in a request; more get 431 |
| `max_parts` | 100 | The most parts `req.multipart()` reads; more are an error |
| `header_timeout_ms` | 10 s | How long a client may take to send a request's line and headers, from its first byte (from connecting, for the first request on a connection); then 408 and the connection closes |
| `body_timeout_ms` | 60 s | How long a client may take to send a body once the headers have arrived; then 408 |
| `idle_timeout_ms` | 60 s | How long a kept-alive connection may wait for its next request; then it closes |
| `write_timeout_ms` | 30 s | How long writing a response may take; for a streamed response, each piece |
| `handler_timeout_ms` | 0 (none) | How long a handler may take; then the client gets 503, the connection closes, and the handler's task is cancelled at the `await` it waits on, running its `defer`s |
| `tls_timeout_ms` | 10 s | How long a new connection's TLS handshake may take. It runs in the connection's own task, so a slow handshake holds up no other connection |
| `max_connections` | 1024 | Connections served at once. With this many open, the server stops accepting; new ones wait in the operating system's queue |
| `shutdown_timeout_ms` | 30 s | After `stop`, how long open connections have to finish the requests they are on |
| `ws_max_message` | 16 MiB | The largest WebSocket message; a larger one closes the connection with 1009 |
| `ws_ping_ms` | 30 s | A WebSocket that has received nothing for this long sends a ping; with nothing at all for twice this, it closes |
| `log` | `false` | Writes one line per request to standard output |

### What the server refuses

Requests are read strictly, so that a proxy in front of the server and the server itself
cannot read one request as two ("request smuggling"). Each of these gets 400 and the
connection closes:

- `content-length` and `transfer-encoding` together, more than one `content-length` (even
  equal ones), or a `content-length` that is not plain digits (`+5`, `5, 5`, ` 5x`);
- a `transfer-encoding` other than exactly `chunked` (501 if it ends in `chunked`, as
  `gzip, chunked`), or any `transfer-encoding` in an HTTP/1.0 request;
- a header continued on the next line (obsolete line folding), a space or other character
  that is not allowed in a header name (`content-length : 5`), a line break or NUL inside a
  value, and more than one `host`;
- a request line that is not `METHOD target HTTP/1.x` with single spaces, or an HTTP version
  other than 1.0 and 1.1 (505);
- a chunked body whose size line or chunk does not end in `\r\n` where it should, whose
  size is followed by anything but `;` and extensions, whose size line or trailer holds a
  control character (a lone CR or LF, which a proxy could take for the end of the line), or
  whose size line is longer than 1 KiB.

A chunked body counts against `max_body` as it arrives, and the bytes of its size lines and
extensions may come to no more than `max_body` and `max_header` together; the server keeps
only the decoded body, not the size lines, so a body sent in many small chunks takes no more
memory than its contents.

A response's headers are checked too, since they often hold text from the request, as in
`http.redirect(req.query("next") ?? "/")`. A header name that is not a token, a header value
or cookie with CR, LF or NUL, which would let that text add headers or a second response of
its own, or a cookie name, value, path or `same_site` with `;` or another control character,
which would add attributes to the cookie: the server sends `500 Internal Server Error`
instead of the response and writes why to standard error, as
`http: GET /login: answered 500 instead of the handler's response: the value of the header
\`location\` holds a line break or NUL`. A 204, 304 or 1xx response is sent without a body,
whatever the handler put in it.

### Keep-alive and shutdown

A connection carries requests one after another (pipelined ones too) until the client sends
`connection: close`, an HTTP/1.0 client leaves out `connection: keep-alive`, a handler's
response sets `connection: close`, a request is refused, or the connection is idle for
`idle_timeout_ms`.

`s.stop()` starts a graceful shutdown. `serve` stops accepting and closes the listening
socket; connections waiting for their next request close at once; a connection in the
middle of a request finishes it, answering with `connection: close`, then closes. After
`shutdown_timeout_ms`, connections still open are closed and their tasks cancelled, and
`serve` returns.

### `Router`

Patterns are paths whose parts may be `:name`, which matches one part, or `*name` at the
end, which matches the rest: `/users/:id`, `/files/*path`. A path that matches only with
another method gets 405 with `allow`; `HEAD` uses the `GET` routes.

| Method | Does |
|---|---|
| `r.get(pattern, h)`, `r.post`, `r.put`, `r.patch`, `r.delete` | A route for one method |
| `r.any(pattern, h)`, `r.route(method, pattern, h)` | Any method; a method given by name |
| `r.use(middleware)` | `type Middleware = fn(Request, Next): Task<Response>`: runs around every request, in the order added. It may answer by itself or call `await next.run(req)` |
| `r.static_files(prefix, dir)` | Files under `dir` for paths under `prefix`, with content types by extension. A folder serves its `index.html`; `..` and hidden names are refused |
| `r.websocket(pattern, h)` | `h: fn(WebSocket): Task<void>` gets the connection once the handshake is done |
| `r.websocket_with_request(pattern, h)` | `h: fn(Request, WebSocket): Task<void>` also gets the request that asked for the upgrade, as sent, to read its query, headers or cookies. Middleware runs first and may refuse the upgrade by answering itself |
| `r.cors(origin)` | Lets pages from `origin` (`"*"` for any) call this server: answers preflight requests and adds `access-control-allow-origin` |
| `r.otherwise(h)` | Answers requests that match no route; by default they get 404 |

### `Request`

Fields: `method`, `target` (the path with its query), `version`, `headers`
(`Map<String, String>`, lower-case names), `body` (`List<u8>`) and `params`.

| Method | Gives |
|---|---|
| `req.path(): str` | The path without the query |
| `req.param(name): String?` | A path parameter, as `id` for `/users/:id` |
| `req.query(name): String?`, `req.queries()` | A query parameter, decoded; all of them |
| `req.header(name): String?` | A header, by name in any case |
| `req.text(): String` | The body as text; bytes that are not UTF-8 become U+FFFD |
| `req.json(): Result<json.Value>` | The body as JSON |
| `req.form(): Map<String, String>` | The fields of an `application/x-www-form-urlencoded` body |
| `req.multipart(): Result<List<Part>>` | The parts of a `multipart/form-data` body; a `Part` has `name`, `filename`, `content_type`, `headers`, `data` and `text()` |
| `req.cookie(name): String?`, `req.cookies()` | Cookies the client sent |
| `req.keep_alive(): bool` | Whether the client asked to keep the connection open |

### Responses

| Function | Makes |
|---|---|
| `http.text(status, body)`, `http.html(status, body)` | A text or HTML response |
| `http.json(status, value: json.Value)` | A JSON response |
| `http.bytes(status, data, content_type = "application/octet-stream")` | Bytes |
| `http.respond(status, body, content_type)` | Text with any content type |
| `http.empty(status)` | No body |
| `http.redirect(location, status = 302)` | A redirect |
| `http.stream(status, content_type, chunks: Channel<String>, gone: Channel<bool>? = None)` | A body sent in pieces as they arrive on the channel, until it is closed; `gone` is closed once the stream is over (below) |
| `http.event_stream(events: Channel<String>, gone: Channel<bool>? = None)`, `http.event(data, name = "", id = "")` | Server-sent events, each made with `http.event` |

A `Response` has `status`, `headers` and `body`, and the methods
`res.set_header(name, value)`, `res.header(name)` and
`res.set_cookie(name, value, max_age = -1, path = "/", http_only = true, secure = false, same_site = "Lax")`
(a `max_age` of 0 deletes the cookie). Headers and cookies that could break the response
apart get 500 instead (see [What the server refuses](#what-the-server-refuses)).
`cookies` holds the value of each `set-cookie` header: on a response the client got, they are
one by one there, while `headers`, which has one value for each name, joins them with commas.

A streamed body is sent by a task of its own, and a channel never makes its sender wait, so
that task must be told when to stop. The server closes `gone` once the stream is over for any
reason: the client went away (noticed while the stream waits for its next piece, or when a
write fails or takes longer than `write_timeout_ms`), the server stopped, or `chunks` was
closed. The server never closes `chunks` itself, since sending on a closed channel is a panic.

```uni
async fn feed(req: http.Request): http.Response {
    const events = Channel<String>.new()
    const gone = Channel<bool>.new()
    tick(events, gone).detach()
    return http.event_stream(events, gone)
}

async fn tick(events: Channel<String>, gone: Channel<bool>) {
    var n = 0
    while true {
        n += 1
        events.send(http.event("tick {n}"))
        select {
            await gone.receive() => break      // the client has gone
            await time.sleep(1000) => {}
        }
    }
    events.close()
}
```

Without `gone`, nothing tells the task, which goes on sending to a channel nobody reads.

## Clients

```uni
import http

// The blocking versions, in a `main` that is not async.
fn main(): Result<void> {
    const server = http.listen(0)?
    const port = server.port()
    const worker = spawn(() => serve_two(server))

    for path in ["/a", "/b"] {
        const res = http.get_blocking("http://127.0.0.1:{port}{path}")?
        print("{res.status} {res.header("content-type") ?? ""} {res.text()}")
    }
    worker.wait()?
}

@blocking
fn serve_two(server: http.Server): Result<void> {
    server.handle_one_blocking(answer)?         // one connection each
    server.handle_one_blocking(answer)?
    // The listening socket closes when the last copy of the server is dropped.
}

fn answer(req: http.Request): http.Response {
    return http.text(200, "you asked for {req.path()}")
}
```

```
200 text/plain; charset=utf-8 you asked for /a
200 text/plain; charset=utf-8 you asked for /b
```

| Async | Blocking | Does |
|---|---|---|
| `http.get(url)` | `http.get_blocking(url)` | A `GET` on a new connection, closed after the response |
| `http.post(url, body, content_type = "application/json")` | `http.post_blocking` | A `POST` with a text body |
| `http.send(method, url, headers, body: [u8])` | `http.send_blocking` | Any request; the body is bytes, as `Client.send` takes it |

Each gives a `Result<Response>`; `r.is_success()` tells whether the status is 2xx, and `r.text()`,
`r.json()` and `r.header(name)` read it. Header lookups ignore case.

A `http.Client` keeps connections open for later requests to the same server. Its fields, all
optional, with defaults meant for talking to servers on the internet:

| Field | Default | |
|---|---|---|
| `timeout_ms` | 30 s | How long one read or write may wait with nothing moving |
| `connect_timeout_ms` | 10 s | How long connecting may take, looking up the name included |
| `tls_timeout_ms` | 10 s | How long the TLS handshake may take |
| `total_timeout_ms` | 120 s | How long a whole request may take, redirects and waiting for a free connection included, to the last byte of the body; 0 for no limit |
| `max_body` | 64 MiB | The largest response body, after decompression; 0 for no limit |
| `max_header` | 64 KiB | The largest response status line and headers |
| `max_redirects` | 5 | Redirects to follow; 0 returns the redirect itself |
| `allow_downgrade` | `false` | Whether to follow a redirect from `https` to `http`; left false, it is an error |
| `headers` | none | Sent with every request |
| `keep_alive` | `true` | Whether to keep connections for later requests |
| `max_per_host` | 64 | Connections open at once to one server; more requests wait for one, within `total_timeout_ms`; 0 for no limit |
| `cut` | none | An `http.Cut`, which ends requests that wait for their answer from another thread: [Ending a request](#ending-a-request) |
| `max_idle_per_host` | 8 | Unused connections kept for each server |
| `idle_timeout_ms` | 60 s | How long a kept connection may wait unused before it is closed rather than reused |
| `verify` | `true` | Whether to check the server's certificate for `https` |
| `ca_file` | `""` | A PEM file of certificates to trust instead of the system's |

Its methods are `c.get(url)`, `c.post(url, body, content_type)`,
`c.send(method, url, headers, body: [u8])`, the same with `_blocking`, and `c.close()`, which
takes the client and closes the connections it kept, for every copy. Without it they close
when the last copy of the client is dropped. Copies share the kept connections, so to change a
limit for one request, change a copy: `var big = client.copy()`, `big.max_body = 1 << 30`.

A kept connection the server has closed is noticed when nothing comes back on it, and the
request is sent once more on a new connection, but only if it may be: if it had not all been
written, or its method is one that does the same done twice as once (`GET`, `HEAD`,
`OPTIONS`, `TRACE`, `PUT`, `DELETE`). A `POST` or `PATCH` that was written and then met a
closed connection fails, since the server may have acted on it before closing:
`the server closed a kept connection without answering, after the request was sent; a POST
is not sent again by itself, ...`. Before sending one on a kept connection, the client checks
that the server has not closed it already (`conn.is_idle()`, which does not wait), so the usual
case of a server that closes idle connections sooner than the client does is not an error. A
`POST` that must be retried needs an idempotency key or a check that it took effect, which
only the program can do.

Kept connections that wait longer than `idle_timeout_ms` are closed the next time the client
is used, for any server; servers the client no longer has connections to are forgotten. A
response whose end is not known from its headers (no `content-length` and not chunked) is
read until the server closes, and its connection is not kept.

Redirects (301, 302, 303, 307, 308) are followed, turning a `POST` into a `GET` where HTTP
says to. A redirect to another server (scheme, host or port) does not carry `authorization`,
`cookie` or `proxy-authorization`, whether given to the request or in `headers`. Requests go
through the proxy named by `https_proxy` or `http_proxy` (either case), with `CONNECT` for
HTTPS and `proxy-authorization` from `http://user:password@host:port`, except for hosts in
`no_proxy` and this computer. The proxy itself is spoken to in plain HTTP. `https` needs
OpenSSL; see [`net`](net.md#tls).

Header names and values given to a request are checked: a name that is not a token, or a
value with a line break, is an error rather than a second request. So is the URL: a space or
a control character anywhere in it, a host that is not a name or an address, or a port that
is not a number is an error, so that text put into a URL
(`http.get("http://api/users/{name}")`) cannot add a request of its own; `url.encode` makes
such text safe. An IPv6 address is written in brackets, `http://[::1]:8080/`. The fragment
after `#` is not sent. A redirect's `location` is checked the same way, and a response whose
header lines hold a lone CR or LF is an error. Informational responses (`100 Continue`,
`103 Early Hints`) skipped before the real one may together be no larger than `max_header`,
and a chunked response is read by the same rules as a chunked request (see
[What the server refuses](#what-the-server-refuses)).

### Streaming responses

`send_streaming` sends a request like `send` but returns as soon as the status and headers have
come, and the body is read as it arrives. That is what a server that writes its answer a
little at a time needs, such as a language model's `/v1/chat/completions` with
`"stream": true`, which sends each token as a server-sent event:

```uni
import http
import io

async fn main(): Result<void> {
    var headers = Map<String, String>.new()
    headers["content-type"] = "application/json".copy()
    const body = "\{\"model\": \"local\", \"stream\": true, \"messages\": [\{\"role\": \"user\", \"content\": \"Hi\"\}]\}"
    const res = await http.send_streaming("POST", "http://127.0.0.1:1234/v1/chat/completions", headers, body.bytes().to_list())?
    if !res.is_success() {
        print("the server said {res.status}: {(await res.collect())?.text()}")
        return
    }
    while const e = await res.next_event()? {
        if e.data == "[DONE]" {
            break
        }
        io.write(e.json()?.text_at("choices.0.delta.content") ?? "")
    }
    print("")
}
```

| Async | Blocking | Does |
|---|---|---|
| `http.send_streaming(method, url, headers, body: [u8])`, `c.send_streaming(...)` | `send_streaming_blocking` | A `StreamingResponse` once the headers have come; redirects are followed first |
| `s.next()` | `s.next_blocking()` | The next piece of the body as `List<u8>`, as it arrived: each chunk of a chunked body whole, otherwise what one read gave; `None` at the end |
| `s.next_event()` | `s.next_event_blocking()` | The next server-sent event of the body, or `None` at its end |
| `s.collect()` | `s.collect_blocking()` | The rest of the body as a `Response` |

A `StreamingResponse` has `status`, `headers` and `cookies`, `s.header(name)` and `s.is_success()`.
`s.close()` stops reading early; the connection is closed, since the rest of the body is still
on it. One read to the end goes back to the client to be used again, as after `send`.

A body that ends before its end, or that cannot be read further for another reason, gives the
error each time it is read, never `None`: `None` always means that the whole body came. A read
that waits longer than `timeout_ms` gives an error that `http.is_timeout` recognizes and ends
nothing, so a loop can use a short limit to look at something else, such as a Stop button, and
then read on. `collect` is the exception: after any error the connection is closed.

The client's limits apply as they do to `send`, with two differences: `total_timeout_ms` limits
only the wait for the headers, since a stream may rightly last longer than any limit, and
`timeout_ms` limits each wait for the next piece. `max_body` limits the bytes read in all. The
body is not decompressed, so the request asks for `accept-encoding: identity` unless it gives
that header itself, and a response that is compressed anyway is an error.

Events are read as the HTML standard says (`text/event-stream`): `data` lines are joined with
`\n`, an event's `name` is `"message"` unless an `event` line names it, `id` is the last id
seen, and comments and events with no data are skipped. `e.json()` parses an event's data.
`http.EventDecoder` does the same for bytes from anywhere else: `d.feed(bytes)` adds what came
and `d.next()` gives each whole event, with `d.last_id()` and `d.retry_ms()` for reconnecting.

### Ending a request

A streamed response is ended with `res.close()`, from any thread. Before its headers have come
there is no response to close, and a model can take a minute to begin: an `http.Cut` ends the
request then.

```uni
const cut = http.Cut {}
const client = http.Client { cut: Some(cut.copy()) }
const t = spawn(() => client.send_streaming_blocking("POST", url, headers, body))
cut.now()                     // the Stop button: the wait ends, and the connection closes
const why = t.wait().err()    // http.is_cut(why!) is true
cut.renew()                   // requests can be made again
```

Until `renew`, every request made with it fails at once, so one that was about to be sent when
`now` was called isn't sent either. A connection still being opened is given up when it opens.

## WebSockets

| | |
|---|---|
| `http.websocket(url, timeout_ms = 30000, headers = {}): Task<Result<WebSocket>>` | Opens a `ws://` or `wss://` connection; connecting and both handshakes together may take `timeout_ms`. `headers`, a `Map<String, String>`, go with the handshake, such as the `origin` a server asks for |
| `ws.receive(): Task<Result<Message?>>` | The next message; `None` once the connection has closed. Pings are answered |
| `ws.send(text)`, `ws.send_bytes(data)`, `ws.ping()` | Tasks |
| `ws.close(code = 1000)` | Starts the closing handshake, for every copy; it takes `ws`. The connection closes when the handshake ends, or when the last copy is dropped |
| `enum Message { Text(text: String), Binary(data: List<u8>) }` | What `receive` gives |

Copies of a `WebSocket` refer to the same connection, so one task may receive while others
send. On a server, `r.websocket(pattern, h)` hands `h` the connection.

A `WebSocket` has three fields that may be changed:

| Field | Default | |
|---|---|---|
| `max_message` | 16 MiB (a server's `ws_max_message`) | The largest message, in one frame or several; a larger one closes the connection with 1009 and `receive` fails |
| `ping_ms` | 30 s (a server's `ws_ping_ms`) | With nothing received for this long, `receive` sends a ping; with nothing at all for this long again, the connection closes and `receive` fails with an error `net.is_timeout` recognizes. 0 waits for ever |
| `close_timeout_ms` | 5 s | After `close`, how long `receive` waits for the other side's close before closing anyway |

Frames that RFC 6455 does not allow close the connection with 1002 and make `receive` fail:
reserved bits or opcodes, control frames longer than 125 bytes or in pieces, a continuation
with no message to continue, and a client frame without a mask (or a server frame with one).

## Helpers

| Function | Gives |
|---|---|
| `http.is_timeout(e)` | Whether an error is a time limit that ran out, as `net.is_timeout` |
| `http.content_type_for(name)` | The content type for a file name, by extension |
| `http.http_date(unix_ms)` | `Sun, 06 Nov 1994 08:49:37 GMT` |
| `http.reason(status)` | The usual text for a status code, as `Not Found` |

## Running in production

The defaults are chosen for a server open to the internet and a client talking to servers it
does not control; most programs need not change them. What to look at:

- **Put a limit on handlers.** `handler_timeout_ms` is 0, so a handler that waits on a slow
  database holds its connection for as long as it waits. Set it to what the slowest route
  should ever take, such as `handler_timeout_ms: 30000`. Cleanup belongs in `defer`, which
  runs when the handler is cancelled.
- **A handler that panics** (an index out of bounds, `opt!` on `None`) fails its request
  alone: the panic's message and place go to standard error, the client gets `500` with the
  body `internal server error` and its connection closes, and the server goes on with the
  others. Nothing unwinds the function that panicked: its `defer`s do not run, what its
  variables held stays allocated (about 700 bytes for a small `GET`, more for a larger
  request and for whatever the handler had built), and what it was changing stays half
  changed, also behind a `Mutex`, whose lock is released. Treat each panic as a bug to fix:
  watch standard error, and restart the process if they become frequent. A panic in blocking
  code the handler runs with `spawn`, in a `drop`, or in a function C calls still ends the
  program, and `run_blocking` and `handle_one_blocking` do not contain panics (SPEC.md
  section 7).
- **Size limits to what the routes take.** `max_body` is 10 MiB for every route; a JSON API
  wants less, an upload route more. Check sizes again in the handler when a route allows less.
- **Slow clients** cannot hold connections: a request's headers must arrive within
  `header_timeout_ms` (10 s) of its first byte, its body within `body_timeout_ms` (60 s), and
  an idle connection closes after `idle_timeout_ms` (60 s). Lower them behind a load balancer
  that buffers requests.
- **Too many clients.** At `max_connections` (1024) the server stops accepting, and the
  operating system queues new connections (up to 4096, or `net.core.somaxconn` if that is less) and then refuses them. Keep it below the
  process's file limit (`ulimit -n`), leaving room for files and database connections.
- **Behind a proxy**, the proxy and the server must agree where each request ends. The server
  refuses every ambiguous request (see [What the server refuses](#what-the-server-refuses)),
  so a proxy that passes one through gets 400 rather than a second, hidden request.
- **Stopping.** On a signal, call `server.stop()` and `await` the `serve` task: requests in
  flight finish for up to `shutdown_timeout_ms` (30 s). Keep it below the time the process
  manager waits before killing the process.
- **WebSockets** are closed when nothing arrives for twice `ws_ping_ms`, so connections to
  clients that vanished do not pile up. Messages are at most `ws_max_message` (16 MiB); lower
  it for chat-sized messages.
- **The client** gives up on a request after `total_timeout_ms` (120 s) and on a silent
  server after `timeout_ms` (30 s), reads at most 64 MiB of body (also after decompressing,
  so a gzip bomb fails rather than filling memory), refuses redirects from `https` to `http`,
  and keeps at most 64 connections to one server. Raise `max_body` and `total_timeout_ms`
  together for large downloads.
- **TLS** is checked by default. `verify: false` is for tests only; use `ca_file` for a
  private certificate authority. Clients and servers speak TLS 1.2 or newer.
- **Streams** (`http.stream`, `http.event_stream`) need their `gone` channel, so that the
  task sending the pieces stops when the client leaves; otherwise it sends for ever to a
  channel that nobody reads, and its memory grows.

## Errors

Client calls fail with the network error (see [`net`](net.md#errors)) or a message about a
bad URL or response; a status such as 404 or 500 is not an error, so check `r.status` or
`r.is_success()`. On the server, a handler always returns a `Response`; requests that are too large,
too slow or ambiguous are answered with 400, 408, 413, 414, 431, 501 or 505 before they reach
it, a handler that takes longer than `handler_timeout_ms` is answered with 503, and one that
panics with 500 (see [Running in production](#running-in-production)).

Client errors about limits: `the server's response headers are larger than N bytes`,
`the response body is larger than N bytes`, `cannot decompress gzip data: it decompresses to
more than N bytes, the limit`, `the request took longer than its time limit: timed out`, and
`cannot follow the redirect from A to B: it would leave https for http`. Time limits end in
`timed out`, which `http.is_timeout` (and `net.is_timeout`) recognizes.

## Old names

These still work and warn (W0002); see [api-guidelines.md](api-guidelines.md).

| Old | New |
|---|---|
| `r.ok()` | `r.is_success()`, which `uni fix` writes: `ok()` on a `Result` gives an optional, so a `bool` method of that name read wrongly |
| `http.encode(text)` | `url.encode(text)`, which is the same |
| `http.decode(text)` | `url.decode_form(text)`, which reports a bad escape instead of keeping it |

`http.send` and `send_blocking` take the body as `[u8]`, as `Client.send` does; before, they
took `str`. Write `"text".bytes().to_list()`, or use `post` for text.
