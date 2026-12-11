# 0028: The HTTP client retries only what may be sent twice, streams say when the client has gone, and JSON keeps integers exactly

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 13 (`encoding`, `json`, `http` server and client);
  docs/std/http.md, json.md, encoding.md, net.md; `std http`, `json`, `encoding`, `template`,
  `bson`; the pull request that adds this record

## Context

An audit of the network modules found behaviour that was chosen on purpose, or followed from
how a type was made, and that goes wrong in production:

- **The client sent a `POST` twice.** When a kept connection closed after a request was
  written and before any answer came, the client sent the request again on a new connection
  (docs/std/http.md said so). A server that had acted on the request and then closed (a
  restart, a crash, a load balancer dropping the connection) acted on it twice: in testing, a
  charge was made twice.
- **Streamed responses had no way to tell their producer that the client had gone.** A
  stream's pieces come from a task that sends them to a channel, which never makes the sender
  wait. When the client left, the server stopped reading the channel but nothing told the
  task: it went on sending, and memory grew by about 1 MB/s for ever per abandoned
  server-sent-events stream. The server could not close the channel instead, since sending on
  a closed channel is a panic, which would end the whole process.
- **JSON numbers were `f64`.** `json.int(9007199254740993)` wrote `9007199254740992.0`, so
  64-bit ids, as Twitter's and Discord's APIs use, changed on the way through, and whole
  numbers of 1e15 or more were written with `.0`.
- **`encoding.base64_decode` accepted anything it could read something from**: mixed
  alphabets, text after the padding, any number of `=`, impossible lengths. One value had many
  spellings, which matters when base64 is compared or used as a key, as in tokens.
- **Response headers were not checked.** Text from a request reached headers unchanged, so
  `http.redirect(req.query("next")!)` let a client add headers or a whole second response.

## Decision

- **The client retries a request on a new connection only when that cannot do it twice:**
  when the request had not all been written, or its method is idempotent (`GET`, `HEAD`,
  `OPTIONS`, `TRACE`, `PUT`, `DELETE`; RFC 9110, 9.2.2). A `POST` or `PATCH` that was written
  and got no answer fails with an error that says it was not sent again. So that the common
  case, a server that closes idle connections sooner than the client, does not turn into
  errors, the client first checks that a kept connection is still open before sending a
  non-idempotent request on it, with `net.Conn.is_idle()`: a peek at the socket that never
  waits, where the end, any bytes or an error mean the connection is not used again.
- **`http.stream` and `http.event_stream` take an optional `gone: Channel<bool>`,** which the
  server closes once the stream is over for any reason: the client went away, a write failed
  or timed out, the server stopped, or the pieces' channel was closed. While a stream waits
  for its next piece, the server watches the connection, so a client that leaves is noticed
  at once rather than at the next write. The producer stops with
  `select { await gone.receive() => break ... }` or `gone.is_closed()`. The server never
  closes the pieces' channel itself.
- **`json.Value` has an `Int(value: i64)` variant.** A number written without a fraction or
  an exponent that fits in an `i64` is read as an `Int` and written back as the same digits;
  `json.int` makes one. Every other number is still a `Number(f64)`. `as_int` gives an `Int`
  exactly and a `Number` only when it cannot have been rounded (no fraction, at most 2^53);
  `as_number` gives either as a float. A whole `Number` inside the range of `i64` is written
  as an integer. `items()` and `items_of(key)` give an array's elements as a slice, so that a
  loop over a large array does not copy it once per element as `get(...).at(i)` does.
- **`encoding.base64_decode` is strict:** only text an encoder could write, with spaces and
  line breaks skipped, is accepted.
- **The server checks a handler's response before sending it.** A header name that is not a
  token, a header value or cookie with CR, LF or NUL, or a cookie part with `;` or a control
  character makes it answer 500 instead, and write why to standard error.

## Alternatives

- **Retrying every method, as before,** is what some clients do, and it is wrong for any
  request with an effect. Never retrying would make every request on a kept connection fail
  now and then. Go's client is close to the rule chosen here: it retries a request that was
  not written, and an idempotent one.
- **For streams, letting `send` on a closed channel do nothing, or report it,** would let
  the server close the channel. That changes the language's channels for every program, and
  belongs with the channel design, not with HTTP; another fix is looking at channels. A
  `Request` field to wait on was also considered; it would cost a channel per request, where
  only streams need one.
- **For JSON, keeping `f64` and the digits of the text beside it** would keep the enum as it
  was, but every value would carry a string, and numbers made in the program would still
  lose digits. `Number` holding an `i64` or an `f64` in one variant would hide which one a
  value is from `match`.
- **Percent-encoding spaces and control characters in client URLs** instead of refusing them
  would hide a program's mistake (text put in a URL without `url.encode`) and still let `/`,
  `?` and `#` in that text change the request.

## Consequences

- A program that relied on the client sending a `POST` again must now retry itself, with an
  idempotency key or a check that the first one did not take effect.
- `json.Value` gains a variant, so a `match` on one without `_` must add an `Int` arm; before
  1.0 that is allowed, and the standard library's own matches (`template`, `bson`) were
  updated. Integers read from JSON now `match` as `Int`, not `Number`. Every `Value` built or
  read the old way still converts the same through `as_int` and `as_number`, and the text it
  writes is the same except for whole numbers of 1e15 or more, now written without `.0`.
- Base64 text that decoded before may now be an error, if no encoder could have written it.
- A handler that put such text in a header used to send a broken response; it now sends 500,
  which the program's author sees on standard error.
