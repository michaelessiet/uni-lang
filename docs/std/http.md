# `http`

HTTP/1.1 servers and clients, over TCP and over TLS for `https`, and WebSockets. Written in
Uni ([`compiler/std/http.uni`](../../compiler/std/http.uni)) on [`net`](net.md).

The server answers each connection in a task of its own, keeps connections alive between
requests, limits sizes and times, and routes requests to async handlers through a `Router`
with path parameters, middleware, static files, CORS and WebSockets. The client reuses
connections, follows redirects, goes through proxies and has time limits. Header names are
kept in lower case.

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
| `http.listen(port, config = Config {}): Result<Server>` | Listens on `port` of every address; port 0 picks a free one |
| `http.listen_tls(port, cert_file, key_file, config = Config {}): Result<Server>` | The same with TLS, given PEM files |

### `Server`

| Method | Does |
|---|---|
| `s.serve(own router): Task<Result<void>>` | Routes every connection, each in a task of its own, until `s.stop()`; then open connections finish and it returns |
| `s.run(own handler): Task<Result<void>>` | The same with one handler for every request |
| `s.stop()` | Stops accepting connections |
| `s.port(): i64` | The port it listens on |
| `s.handle_one(own handler): Task<Result<void>>` | Waits for one connection, answers its requests, and returns when it closes |
| `s.handle_one_blocking(handler: fn(Request): Response)`, `s.run_blocking(handler)` | One connection, or every connection until `stop`, on this thread with a handler that is not async |
| `s.close()` | Closes the listening socket at once, for every copy of the server; it takes `s`. Without it, the socket closes when the last copy is dropped |

### `Config`

| Field | Default | |
|---|---|---|
| `max_body` | 10 MB | The largest request body; larger ones get 413 |
| `max_header` | 64 KB | The largest request line and headers; larger ones get 431 |
| `request_timeout_ms` | 30 s | How long a client may take to send a request once started; then 408 |
| `idle_timeout_ms` | 60 s | How long a kept-alive connection may wait for its next request |
| `write_timeout_ms` | 30 s | How long a response may take to be written |
| `max_connections` | 1024 | Connections served at once; more wait to be accepted |
| `log` | `false` | Writes one line per request to standard output |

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
| `http.stream(status, content_type, chunks: Channel<String>)` | A body sent in pieces as they arrive on the channel, until it is closed |
| `http.event_stream(events: Channel<String>)`, `http.event(data, name = "", id = "")` | Server-sent events, each made with `http.event` |

A `Response` has `status`, `headers` and `body`, and the methods
`res.set_header(name, value)`, `res.header(name)` and
`res.set_cookie(name, value, max_age = -1, path = "/", http_only = true, secure = false, same_site = "Lax")`
(a `max_age` of 0 deletes the cookie).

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
| `http.send(method, url, headers, body: str)` | `http.send_blocking` | Any request |

Each gives a `Result<Response>`; `r.ok()` tells whether the status is 2xx, and `r.text()`,
`r.json()` and `r.header(name)` read it. Header lookups ignore case.

`http.Client { timeout_ms, max_redirects, headers, keep_alive }` keeps connections open
for later requests to the same server. Defaults: 30 s for each connect, read and write, 5
redirects, no extra headers, keep-alive on. Its methods are `c.get(url)`,
`c.post(url, body, content_type)`, `c.send(method, url, headers, body: [u8])`, the same
with `_blocking`, and `c.close()`, which takes the client and closes the connections it kept, for every copy. Without it they close when the last copy of the client is dropped.

Redirects (301, 302, 303, 307, 308) are followed, turning a `POST` into a `GET` where HTTP
says to. Requests go through the proxy named by `https_proxy` or `http_proxy` (either
case), with `CONNECT` for HTTPS, except for hosts in `no_proxy` and this computer. `https`
needs OpenSSL; see [`net`](net.md#tls).

## WebSockets

| | |
|---|---|
| `http.websocket(url, timeout_ms = 30000): Task<Result<WebSocket>>` | Opens a `ws://` or `wss://` connection |
| `ws.receive(): Task<Result<Message?>>` | The next message; `None` once the connection has closed. Pings are answered |
| `ws.send(text)`, `ws.send_bytes(data)`, `ws.ping()` | Tasks |
| `ws.close(code = 1000)` | Starts the closing handshake, for every copy; it takes `ws`. The connection closes when the handshake ends, or when the last copy is dropped |
| `enum Message { Text(text: String), Binary(data: List<u8>) }` | What `receive` gives |

Copies of a `WebSocket` refer to the same connection, so one task may receive while others
send. On a server, `r.websocket(pattern, h)` hands `h` the connection.

## Helpers

| Function | Gives |
|---|---|
| `http.encode(text)`, `http.decode(text)` | Text made safe for a query (`%XX`), and back |
| `http.content_type_for(name)` | The content type for a file name, by extension |
| `http.http_date(unix_ms)` | `Sun, 06 Nov 1994 08:49:37 GMT` |
| `http.reason(status)` | The usual text for a status code, as `Not Found` |

## Errors

Client calls fail with the network error (see [`net`](net.md#errors)) or a message about a
bad URL or response; a status such as 404 or 500 is not an error, so check `r.status` or
`r.ok()`. On the server, a handler always returns a `Response`; requests that are too large
or too slow are answered with 413, 431 or 408 before they reach it.
