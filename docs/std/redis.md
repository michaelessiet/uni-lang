# `redis`

A client for Redis, and for the servers that speak its protocol: Valkey, KeyDB, Dragonfly.
Written in Uni ([`compiler/std/redis.uni`](../../compiler/std/redis.uni)) on [`net`](net.md),
so it needs nothing installed. It speaks RESP2, or RESP3 when asked for protocol 3.

A `Client` keeps a pool of connections, opened as they are needed, so many tasks can use one
client at once. Each command takes a connection, sends, reads its reply and gives the
connection back. There are typed methods for the common commands, `cmd` for any other, and
pipelines, transactions and publish and subscribe.

```uni
import redis

async fn main(): Result<void> {
    const r = await redis.connect("redis://localhost:6379/0")?
    defer r.close()
    await r.set("greeting", "hello", ex: 60)?
    print(await r.get("greeting")?)
    print(await r.incr("visits")?)
    await r.rpush("queue", ["first", "second"])?
    print(await r.lrange("queue", 0, -1)?)
    await r.hset("user:1", "name", "Ada")?
    print(await r.hgetall("user:1")?)
    print(await r.cmd(["OBJECT", "ENCODING", "visits"])?)
    print(await r.get("missing")?)
}
```

```
Some("hello")
1
["first", "second"]
{"name": "Ada"}
"int"
None
```

## Async and blocking

Every operation that talks to the server has two forms. Without a suffix it is for async
code and returns a task, which waits on the event loop without stopping other tasks:
`await r.get("k")`. With `_blocking` it waits on the current thread, for a `main` that is
not async, a `test` block or a closure given to `spawn`; these are `@blocking`. Both kinds
may share a client, from any thread.

```uni
fn main(): Result<void> {
    const r = redis.connect_blocking("redis://localhost:6379")?
    r.set_blocking("balance", "5")?
    print(r.get_blocking("balance")?)
    r.close()
}
```

Commands that take lists of text, such as `del(keys)`, take `[str]`, so `r.del(["a", name])`
works with any text, and so does a `List<String>` made at run time: `r.del(keys)`.

## Connecting

| | |
|---|---|
| `redis.connect(url): Task<Result<Client>>`, `redis.connect_blocking(url)` | Connects to the server the URL names. The first connection opens here, so a wrong address or password shows at once |
| `redis.connect_with(config): Task<Result<Client>>`, `redis.connect_with_blocking(config)` | The same with a `Config` |
| `redis.parse_url(url): Result<Config>` | The `Config` a URL stands for; an error starts `invalid Redis URL:` |

URLs are `redis://[[user]:password@]host[:port][/db][?options]`, or `rediss://` for TLS. The
user and password may hold `%XX` escapes, as `redis://app:p%40ss@cache:6380/2`. An IPv6
address goes in brackets: `redis://[::1]:6379`. The options are `protocol` (2 or 3), `name`, `connect_timeout_ms`,
`timeout_ms`, `max_connections`, `acquire_timeout_ms`, `idle_timeout_ms`, `max_lifetime_ms`,
`db`, and for TLS `verify` (`true` or `false`) and `ca_file`:
`redis://localhost/2?protocol=3&name=worker`.

Each new connection logs in (`AUTH`, or `HELLO 3 AUTH` for protocol 3), selects the database
and sets its name, in one round trip.

### `Config`

The fields are named as in the other database clients (`postgres`, `mysql`, `mongodb`).

| Field | Default | |
|---|---|---|
| `host` | `"127.0.0.1"` | A name or an address |
| `port` | `6379` | |
| `tls` | `net.TlsMode.Disable` | `VerifyFull` for `rediss://`, `Require` for `rediss://...?verify=false`; see TLS below |
| `ca_file` | `""` | With TLS, a PEM file of certificates to trust instead of the system's |
| `user` | `""` | An ACL user; empty for the default user |
| `password` | `""` | Empty for a server without one |
| `db` | `0` | The database number, chosen with `SELECT` |
| `app_name` | `""` | The URL's `name`: the connections' name, set with `CLIENT SETNAME`; empty for none |
| `protocol` | `2` | 2 for RESP2; 3 for RESP3, asked for with `HELLO 3` (Redis 6 or newer) |
| `connect_timeout_ms` | `10000` | How long connecting, TLS and logging in may take together; 0 for no limit |
| `timeout_ms` | `10000` | How long each read or write may wait once connected; 0 for no limit |
| `max_connections` | `10` | How many connections the client may have open at once |
| `acquire_timeout_ms` | `30000` | How long a command may wait for a connection when all are in use; then an error `redis.is_timeout` recognizes. 0 waits for ever |
| `idle_timeout_ms` | `600000` (10 min) | How long a connection may wait unused before it is closed rather than used |
| `max_lifetime_ms` | `3600000` (1 h) | How long a connection may live; then it is closed when next taken |

## `Client`

Copies of a `Client` refer to the same pool, so a task or a thread can be given a
`r.copy()`. Close it when done.

### Any command

| | |
|---|---|
| `r.cmd(args: [str]): Task<Result<Reply>>`, `r.cmd_blocking(args)` | Runs a command of text arguments, as `["SET", "k", "v"]` |
| `r.run(c: Command): Task<Result<Reply>>`, `r.run_blocking(c)` | Runs a command made with `redis.command`, whose arguments may be any bytes |
| `r.ping()`, `r.ping_blocking()` | `Result<void>` |
| `r.close()` | Closes the connections; commands already running finish first, and later ones on a copy fail. It takes the value, so using it afterwards is a compile error; copies see the close. Without `close`, the connections are closed when the last copy is dropped |

Choose the database in the URL or the `Config`, not with `SELECT` through `cmd`, which would
change one connection of the pool only.

### Strings

| | |
|---|---|
| `r.get(key): Result<String?>` | The value as text (U+FFFD where it is not UTF-8); `None` when there is none |
| `r.get_bytes(key): Result<List<u8>?>` | The value as bytes, exactly as stored |
| `r.set(key, value, ex = 0, px = 0, nx = false, xx = false): Result<bool>` | Sets it, to expire after `ex` seconds or `px` milliseconds when above 0; `nx` only when missing, `xx` only when present. Gives whether it was set |
| `r.set_bytes(key, value: [u8], ex, px, nx, xx): Result<bool>` | The same with bytes |
| `r.del(keys: [str]): Result<i64>` | Deletes keys; how many there were |
| `r.exists(keys: [str]): Result<i64>` | How many of them exist |
| `r.incr(key)`, `r.incrby(key, by)`, `r.decr(key)`, `r.decrby(key, by)` | `Result<i64>`: the new value; a missing key counts as 0 |
| `r.mget(keys: [str]): Result<List<String?>>` | The values, in order |
| `r.mset(pairs: [(str, str)]): Result<void>` | Sets each key to its value, at once |
| `r.expire(key, seconds): Result<bool>` | Whether the key exists to expire |
| `r.ttl(key): Result<i64>` | Seconds left; -1 when it does not expire, -2 when it does not exist |
| `r.keys(pattern): Result<List<String>>` | Every key that matches, as `user:*`. It goes through the whole database at once; prefer `scan` on a large one |
| `r.scan(cursor = "0", pattern = "*", count = 0): Result<Page>` | One page of matching keys: start at `"0"` and go on with `page.cursor` until it is `"0"` again |
| `r.scan_all(pattern = "*"): Result<List<String>>` | Every matching key through `scan`, each once |

`Page { cursor: String, keys: List<String> }`.

### Hashes

| | |
|---|---|
| `r.hget(key, field): Result<String?>`, `r.hget_bytes(key, field)` | A field's value |
| `r.hset(key, field, value): Result<bool>`, `r.hset_bytes(key, field, value: [u8])` | Sets a field; whether it is new |
| `r.hgetall(key): Result<Map<String, String>>` | Every field and its value |
| `r.hdel(key, fields: [str]): Result<i64>` | Removes fields; how many there were |
| `r.hincrby(key, field, by): Result<i64>` | Adds to a field's integer |

### Lists

| | |
|---|---|
| `r.lpush(key, values: [str])`, `r.rpush(key, values: [str])` | `Result<i64>`: adds at the start or the end; the new length |
| `r.lpop(key)`, `r.rpop(key)` | `Result<String?>`: takes from the start or the end |
| `r.lrange(key, start, stop): Result<List<String>>` | From `start` to `stop`, both included; negative positions count from the end, so `0, -1` is all |
| `r.llen(key): Result<i64>` | |
| `r.blpop(keys: [str], timeout_ms)`, `r.brpop(keys, timeout_ms)` | `Result<(String, String)?>`: takes from the first list that has an element, waiting up to `timeout_ms` (0 for ever) for one; the list's key and the value, or `None` when the time ran out. The connection is held while it waits |

### Sets and sorted sets

| | |
|---|---|
| `r.sadd(key, members: [str])`, `r.srem(key, members: [str])` | `Result<i64>`: how many were added or removed |
| `r.smembers(key): Result<List<String>>` | In no particular order |
| `r.sismember(key, member): Result<bool>` | |
| `r.zadd(key, score: f64, member): Result<bool>` | Adds a member or changes its score; whether it is new |
| `r.zrange(key, start, stop): Result<List<String>>` | By rank, lowest score first |
| `r.zrange_withscores(key, start, stop): Result<List<(String, f64)>>` | With each member's score |
| `r.zrem(key, members: [str]): Result<i64>` | |
| `r.zscore(key, member): Result<f64?>` | `None` when it is not in the set |
| `r.zincrby(key, by: f64, member): Result<f64>` | The new score |

Each has a `_blocking` version with the same arguments: `r.hget_blocking(key, field)`.

### Publishing

| | |
|---|---|
| `r.publish(channel, message): Result<i64>`, `r.publish_bytes(channel, data: [u8])` | Sends a message; how many subscribers got it |
| `r.subscriber(): Task<Result<Subscriber>>`, `r.subscriber_blocking()` | A connection of its own for subscribing, outside the pool |

## Pipelines

A `Pipeline` holds commands to send at once, whose replies are read together: one round
trip for all of them. Error replies stay in the list as `Reply.Error`, and the others still
run.

```uni
var p = redis.Pipeline {}
p.cmd(["SET", "n", "10"])
p.cmd(["INCRBY", "n", "5"])
p.cmd(["GET", "n"])
print(await r.pipeline(p)?)          // [OK, 15, "15"]
print(await r.multi(p)?)             // the same between MULTI and EXEC
```

| | |
|---|---|
| `p.cmd(args: [str])`, `p.add(c: Command)` | Adds a command |
| `p.len()`, `p.clear()` | |
| `r.pipeline(p): Result<List<Reply>>`, `r.pipeline_blocking(p)` | Sends them and gives their replies, in order |

## Transactions

| | |
|---|---|
| `r.multi(p): Result<List<Reply>>`, `r.multi_blocking(p)` | Runs the pipeline between `MULTI` and `EXEC`. When a command cannot be queued (a wrong number of arguments) none runs, and this gives the error; so does an `EXEC` that gives nil, when Redis did not run the transaction |
| `r.transaction(body): Result<List<Reply>?>` | An optimistic transaction: `body: fn(Client): Task<Result<Pipeline>>` gets a client that holds one connection, where it may `watch` keys and read them, and gives back the commands to run. Gives `None`, having run nothing, when a watched key changed before `EXEC`; try again then. An error from `body` runs nothing and comes back |
| `r.transaction_blocking(body)` | `body: fn(Client): Result<Pipeline>` |
| `tx.watch(keys: [str])`, `tx.unwatch()` and their `_blocking` versions | `Result<void>` |

```uni
// Adds 10 to a balance kept as text, unless it changes meanwhile.
async fn deposit(r: redis.Client): Result<bool> {
    const replies = await r.transaction(async (tx) => {
        await tx.watch(["balance"])?
        const now = i64.parse(await tx.get("balance")? ?? "0".copy())?
        var p = redis.Pipeline {}
        p.cmd(["SET", "balance", "{now + 10}"])
        return p
    })?
    return replies != None
}
```

The connection goes back to the pool once `EXEC` (or the `UNWATCH` after an error from `body`)
has run on it. A transaction that ends any other way, as when its task is cancelled, closes its
connection, which may still be watching keys.

## Publish and subscribe

A `Subscriber` is a connection that listens for messages. One task may wait in `receive` while
others subscribe and unsubscribe. Copies refer to the same connection.

```uni
async fn listen(sub: redis.Subscriber): Result<void> {
    while const m = await sub.receive()? {
        print("{m.channel}: {m.text()}")
        if m.text() == "bye" {
            return
        }
    }
}

async fn main(): Result<void> {
    const r = await redis.connect("redis://localhost:6379")?
    defer r.close()
    const sub = await r.subscriber()?
    defer sub.close()
    await sub.subscribe(["news"])?
    const listening = listen(sub)
    await r.publish("news", "hello")?
    await r.publish("news", "bye")?
    await listening?
}
```

```
news: hello
news: bye
```

| | |
|---|---|
| `sub.subscribe(channels: [str])`, `sub.psubscribe(patterns: [str])` | `Task<Result<void>>`: listens to channels, or to every channel that matches a pattern such as `news.*`. Returns once the server has confirmed, or, when another task is waiting in `receive`, once sent |
| `sub.unsubscribe(channels: [str])`, `sub.punsubscribe(patterns: [str])` | Stops; an empty list stops them all |
| `sub.receive(timeout_ms = 0): Task<Result<Message?>>` | The next message, waiting up to `timeout_ms` for each read (0 for no limit); `None` once the subscriber is closed or the server closed the connection. Running out of time is an error that `redis.is_timeout` recognizes, and `receive` may be called again. It is named as `Channel.receive` is, and was `next` before |
| `sub.close()` | Closes the connection, for every copy; a task waiting in `receive` gets `None`. It takes `sub`; a subscriber that is dropped is closed with its last copy |
| `sub.subscribe_blocking`, `psubscribe_blocking`, `unsubscribe_blocking`, `punsubscribe_blocking`, `receive_blocking` | The same, on this thread |
| `Message { channel, pattern, data }`, `m.text()` | `data` is `List<u8>`; `pattern` is the one it matched, for `psubscribe`, else empty. `print(m)` shows `channel: text` |

## `Reply`

What the server sends back: `enum Reply { Simple(text), Error(message), Int(value),
Bulk(data), Nil, Array(items), Double(value), Bool(value), Big(digits), Map(entries),
Set(items), Push(items) }`. RESP2 has the first six; RESP3 adds the others. A bulk string's
`data` is `List<u8>`, a map's `entries` are `List<(Reply, Reply)>` in the server's order.

The typed methods give the same results over RESP2 and RESP3: `hgetall` is a `Map` either
way, and a score an `f64`.

| | |
|---|---|
| `v.is_nil()`, `v.is_error()` | |
| `v.as_text(): String?` | A simple or bulk string (with U+FFFD where it is not UTF-8), or a big number |
| `v.as_bytes(): List<u8>?` | A bulk or simple string |
| `v.as_int(): i64?`, `v.as_float(): f64?` | A number, or a string that holds one |
| `v.as_bool(): bool?` | A RESP3 boolean, or an integer 0 or 1 |
| `v.items(): List<Reply>`, `v.len()`, `v.at(i): Reply` | The elements of an array, set or push (a map's keys and values in turn); `at` gives `Nil` past the end |
| `v.get(key): Reply` | The value for `key` in a map, or in an array of keys and values as RESP2 sends maps; `Nil` when missing |
| `v.to_resp(): List<u8>` | The reply in the protocol's form |
| `print(v)` | `OK`, `(error) ERR ...`, `42`, `"text"`, `nil`, `[1, "a"]`, `{"k": "v"}` |

## The protocol

| | |
|---|---|
| `redis.command(args: [str]): Command` | A command to build on: `c.arg(text)`, `c.arg_bytes(data)`, `c.arg_int(n)`, `c.arg_float(x)`, each giving the command back; `c.encode()` |
| `redis.encode(args: [str]): List<u8>` | A command in the protocol's form |
| `redis.decode(data: [u8]): Result<Reply>` | The first whole reply; an error when it is incomplete or bad |
| `Decoder {}`, `d.feed(data)`, `d.next(): Result<Reply?>`, `d.pending()` | Replies from bytes that arrive in pieces: `next` gives `None` until a whole reply is there |
| `redis.is_timeout(e: Error): bool` | Whether an operation ran out of time |

## Errors

- An error reply to a command becomes its error, with the server's message:
  `WRONGTYPE Operation against a key holding the wrong kind of value`.
- `cannot connect to Redis at 127.0.0.1:6379: Connection refused`.
- `cannot log in to Redis at 127.0.0.1:6379: WRONGPASS invalid username-password pair or user is disabled.`,
  and `cannot start a connection to Redis at ...` when `SELECT` or `CLIENT SETNAME` fails.
- `Redis at 127.0.0.1:6379: cannot read from the connection: timed out`, which
  `redis.is_timeout` recognizes. A command that runs out of time closes its connection, since
  its reply may still come; the pool opens another.
- `Redis at 127.0.0.1:6379 closed the connection`, and `... sent a bad reply: ...` for bytes
  that are not the protocol.
- `the Redis client is closed`, after `close`.
- `bad Redis URL: the port "x" is not a number`, and the like. These never show the password.

A connection kept in the pool that the server has closed meanwhile (after its `timeout`, or a
restart) is noticed when a command on it gets no reply at all; the command then goes on
another connection. One that waited `idle_timeout_ms` or lived `max_lifetime_ms` is closed
rather than used, and a command waits at most `acquire_timeout_ms` for a connection; those
waiting get connections in the order they asked, and one cancelled meanwhile gives its place
back. Every
connection has TCP keep-alive, so a server that vanishes is noticed within about two minutes.

## TLS

`rediss://` (or `tls: net.TlsMode.VerifyFull`) connects with TLS through [`net`](net.md#tls): the server's
certificate is checked against the system's trusted ones, the file `SSL_CERT_FILE` names, or
`ca_file`, and must be valid for the host name, which is also sent in the handshake (SNI).
`?verify=false` (`tls: net.TlsMode.Require`) encrypts without checking, for tests only, and
`VerifyCa` checks the certificate but not its host name. A Redis server cannot offer TLS after
connecting, so `Prefer` is refused when connecting. Client
certificates are not supported yet.

## Notes

- Commands on one connection run one at a time; the pool's size bounds how many run at once.
  A blocking command (`blpop`, `brpop`) holds its connection while it waits.
- The server's own time limit for `blpop` is in seconds with three decimals, which needs
  Redis 6 or newer; the client waits that long plus `timeout_ms` for the reply.
- A blocking command sent through `cmd` waits only `timeout_ms` for its reply; use `blpop`, or
  a `Config` with a longer time.
- RESP3 data the server sends unasked on a client's connection (as from `CLIENT TRACKING`) is
  passed over.
- Sharded channels (`SSUBSCRIBE`) and Redis Cluster are not supported.

## Old names

These still work and warn (W0002), and `uni fix` writes the new name; see
[api-guidelines.md](api-guidelines.md).

| Old | New |
|---|---|
| `redis.open(config)`, `open_blocking` | `redis.connect_with(config)`, `connect_with_blocking` |
| `sub.next(timeout_ms)`, `next_blocking` | `sub.receive(timeout_ms)`, `receive_blocking` |

Fields cannot keep an old name, so these changed outright: `Config.tls: bool` and
`Config.verify` are `Config.tls: net.TlsMode`, `username` is `user`, `name` is `app_name`, and
the connect time limit, which was `timeout_ms`, is `connect_timeout_ms`. A URL error starts
`invalid Redis URL:`.
