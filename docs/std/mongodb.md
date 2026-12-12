# `mongodb`

> **Experimental.** This module is not covered by the stability guarantee yet and may change
> in a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import mongodb` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

A MongoDB client written in Uni over [`net`](net.md)
([`compiler/std/mongodb.uni`](../../compiler/std/mongodb.uni)), with documents from
[`bson`](bson.md). It speaks OP_MSG, the protocol of MongoDB 3.6 and later, logs in with
SCRAM-SHA-256 or SCRAM-SHA-1, uses TLS when the URL asks, and keeps a pool of connections
that any number of tasks and threads may share.

```uni
import bson
@experimental import mongodb

async fn main(): Result<void> {
    const client = await mongodb.connect("mongodb://root:example@127.0.0.1:27017/shop?authSource=admin")?
    defer client.close()
    const people = client.default_database().collection("people")
    await people.drop_collection()?

    _ = await people.insert_many([bson.doc([("name", bson.text("Ada")), ("age", bson.int(36))]), bson.doc([("name", bson.text("Grace")), ("age", bson.int(45))])])?
    await people.update_one(bson.doc([("name", bson.text("Ada"))]), bson.doc([("$inc", bson.object([("age", bson.int(1))]))]))?

    const options = mongodb.FindOptions { sort: bson.doc([("age", bson.int(-1))]), projection: bson.doc([("_id", bson.int(0))]) }
    const cursor = await people.find(bson.doc([("age", bson.object([("$gt", bson.int(30))]))]), options)?
    while const d = await cursor.next()? {
        print(d)
    }
    print(await people.count_documents()?)

    await people.create_index(bson.doc([("name", bson.int(1))]), mongodb.IndexOptions { unique: true })?
    const again = await people.insert_one(bson.doc([("name", bson.text("Ada"))]))
    if const e = again.err() {
        print("code {mongodb.error_code(e)}: {mongodb.is_duplicate_key(e)}")
    }
}
```

```
{"name": "Grace", "age": 45}
{"name": "Ada", "age": 37}
2
code Some(11000): true
```

## Async and blocking

Every operation that talks to the server is async, waiting on the event loop:
`await coll.find(...)`. Each has a `_blocking` version (`find_blocking`, `next_blocking`,
`connect_blocking`, ...) for a `main` that is not async, a test, or a closure given to
`spawn`. Both kinds may use the same client at once.

Each operation takes a connection from the client's pool, or opens one when none is free and
fewer than `maxPoolSize` are open (100 unless the URL says otherwise), and waits for one
otherwise, in the order it asked; one cancelled while it waits gives its place back. A connection that failed in the middle of a reply, or whose task was cancelled, is
closed rather than given back. A new connection sends `hello`, with the client's name and
operating system, then logs in; the salted password is worked out once and kept for the next
connection.

## Connection URLs

`mongodb://[user:password@]host[:port][,host2[:port2]...][/database][?options]`

User names and passwords are percent-encoded where they hold `:`, `/`, `?`, `#`, `[`, `]`,
`@` or `%`. An IPv6 address goes in brackets: `[::1]:27017`. The database in the path is
`client.default_database()` and, without `authSource`, where the user is looked up.

`mongodb.parse_url(url)` reads a URL into a `Config`, and `mongodb.connect_with(config)`
connects with one. The URL options keep the names of MongoDB's connection strings; the `Config`
fields are named as in the other database clients (`postgres`, `mysql`, `redis`): `hosts`,
`user`, `password`, `database`, and the fields below.

| Option | `Config` field | |
|---|---|---|
| `authSource` | `auth_source` | The database the user is defined in; else the URL's database; else `admin` |
| `authMechanism` | `auth_mechanism` | `SCRAM-SHA-256` or `SCRAM-SHA-1`; without it, SCRAM-SHA-256 when the server offers it for the user |
| `tls`, `ssl` | `tls` | `true` to use TLS: `net.TlsMode.VerifyFull`, or as the next options say |
| `appName` | `app_name` | Sent to the server in `hello`, shown in its logs |
| `replicaSet`, `directConnection` | `replica_set`, `direct_connection` | See below |
| `connectTimeoutMS` | `connect_timeout_ms` | How long connecting and logging in may take; 10000 by default |
| `socketTimeoutMS`, `timeoutMS` | `timeout_ms` | How long each read and write may wait; none by default |
| `maxPoolSize` | `max_connections` | How many connections may be open at once; 10 by default, and 0 means 1000 |
| `waitQueueTimeoutMS` | `acquire_timeout_ms` | How long an operation may wait for a connection when all are in use; 30000 by default, 0 for ever. Then an error `mongodb.is_timeout` recognizes |
| `maxIdleTimeMS` | `idle_timeout_ms` | How long a connection may wait unused before it is closed rather than used; 600000 (10 min) by default, 0 for no limit |
| `tlsCAFile` | `ca_file` | A PEM file of the certificates to trust instead of the system's |
| `tlsAllowInvalidCertificates`, `tlsInsecure` | `tls` | `true` to accept any certificate (`TlsMode.Require`): encrypted, but the server is not proved to be who it says. For tests only |
| `tlsAllowInvalidHostnames` | `tls` | `true` to accept a valid certificate for another host name (`TlsMode.VerifyCa`) |
| `readPreference` | `read_preference` | Sent as `$readPreference` with reads when not `primary`, for a direct connection to a secondary |
| `w`, `journal`, `wTimeoutMS` | `write_concern` | The write concern, sent with every write |

Other options, such as `retryWrites` or `compressors`, are ignored. `tlsCertificateKeyFile`,
`loadBalanced=true` and authentication mechanisms other than SCRAM are errors, since the client
cannot do what they ask.

**The pool.** A connection that waited over 10 s in the pool is checked with a `ping` before
it is used; one that waited `maxIdleTimeMS` or lived `max_lifetime_ms` (a `Config` field, 1 h
by default) is closed instead. A connection whose command failed on the network is closed, not
given back. Every connection has TCP keep-alive, so a server that vanishes is noticed within
about two minutes even with no `socketTimeoutMS`. A server that asks for more than 1,000,000
SCRAM iterations is refused, so it cannot keep the client busy for hours.

**Servers.** With one host and no `replicaSet`, or with `directConnection=true`, that server
is used whatever it is. Otherwise the hosts are tried in order and the first that says it is
the writable primary (of `replicaSet`, when given) is used; a secondary that names the primary
adds it to the hosts to try. The chosen server is kept until it cannot be reached, says it is
no longer the primary, or answers a command with one of the codes for that (not writable
primary, stepped down, shutting down, and the like): then that command fails as the server
said, the connections kept to the server are closed, and the next command looks for the
primary again, the same way.

## TLS

`tls=true` uses the system's OpenSSL through [`net`](net.md#tls), with the server's
certificate checked against the system's trusted certificates (or `SSL_CERT_FILE`, or
`tlsCAFile`) and its name against the host, which is also sent in the handshake (SNI).
`tlsAllowInvalidHostnames` and `tlsAllowInvalidCertificates` turn those checks off.

## Functions

| Async | Blocking | |
|---|---|---|
| `mongodb.connect(url): Task<Result<Client>>` | `connect_blocking` | Connects and logs in, keeping the connection in the new client's pool |
| `mongodb.connect_with(config: Config): Task<Result<Client>>` | `connect_with_blocking` | The same with a `Config` |
| `mongodb.parse_url(url): Result<Config>` | | What a URL says, without connecting; an error starts `invalid MongoDB URL:` |
| `mongodb.error_code(e: Error): i64?` | | The server's code in an error from it |
| `mongodb.is_duplicate_key(e)` | | Whether the code is 11000 |
| `mongodb.is_timeout(e)` | | Whether an error is a time limit that ran out |

## `Client`

Copies share the pool. Close it when done.

| Async | Blocking | |
|---|---|---|
| `c.database(name): Database`, `c.default_database()` | | `default_database` is the URL's database, or `test` |
| `c.list_database_names()` | `_blocking` | |
| `c.ping()` | `_blocking` | Checks that the server answers, with the `ping` command |
| `c.close()` | | Closes the pooled connections; later operations on a copy are errors. It takes the value, so using it afterwards is a compile error; copies see the close. Without `close`, the connections are closed when the last copy is dropped |
| `c.server(): Host?` | | The server in use |
| `c.config: shared Config` | | What the URL said; `print(c)` hides the password |

## `Database`

| Async | Blocking | |
|---|---|---|
| `db.collection(name): Collection` | | |
| `db.run_command(cmd): Result<bson.Document>` | `_blocking` | Any command; the reply, or an error when it has `ok: 0` |
| `db.list_collections(filter = {}): Result<List<Document>>` | `_blocking` | The collections' descriptions |
| `db.list_collection_names(): Result<List<String>>` | `_blocking` | Sorted |
| `db.create_collection(name, options = {})` | `_blocking` | Options as `create` takes them: `capped`, `size`, `validator`, ... |
| `db.drop_database()` | `_blocking` | Drops the database (not `drop`, which runs when a value is dropped) |
| `db.name`, `db.client` | | Fields |

## `Collection`

Filters, updates, projections, sorts and pipelines are `bson.Document`s, written as for the
server: `bson.doc([("age", bson.object([("$gt", bson.int(30))]))])`. Each method has a
`_blocking` version.

| Method | |
|---|---|
| `insert_one(doc): Result<bson.Value>` | Its `_id`; a document without one gets a new ObjectId, put first. The document passed in is not changed |
| `insert_many(docs, ordered = true): Result<List<bson.Value>>` | The `_id`s; as many documents in each message as the server takes |
| `find(filter = {}, options = FindOptions {}): Result<Cursor>` | `FindOptions { sort, projection, skip, limit, batch_size, max_time_ms, hint }` |
| `find_one(filter = {}, options = FindOptions {}): Result<Document?>` | |
| `update_one(filter, update, upsert = false): Result<UpdateResult>` | `update` holds operators such as `$set` (an error otherwise) |
| `update_many(filter, update, upsert = false)` | |
| `replace_one(filter, replacement, upsert = false)` | `replacement` holds no operators |
| `delete_one(filter): Result<i64>`, `delete_many(filter)` | How many were deleted |
| `find_one_and_update(filter, update, upsert = false, return_new = false): Result<Document?>` | The document before the change, or after with `return_new` |
| `find_one_and_delete(filter): Result<Document?>` | |
| `count_documents(filter = {}, skip = 0, limit = 0): Result<i64>` | Exact, by an aggregation |
| `estimated_document_count(): Result<i64>` | From the collection's metadata |
| `distinct(field, filter = {}): Result<List<bson.Value>>` | |
| `aggregate(pipeline, options = AggregateOptions {}): Result<Cursor>` | `AggregateOptions { batch_size, max_time_ms, allow_disk_use }` |
| `create_index(keys, options = IndexOptions {}): Result<String>` | The name; `IndexOptions { name, unique, sparse, expire_after_seconds }`. Without a name, one is made from the keys: `age_1_name_-1` |
| `drop_index(name)`, `list_indexes(): Result<List<Document>>` | |
| `drop_collection()` | Drops the collection; one that is not there is fine |
| `namespace(): String`, `database`, `name`, `client` | `"database.name"`, and fields |

`UpdateResult { matched, modified, upserted_id: bson.Value? }`.

## `Cursor`

A cursor holds the documents of one reply and fetches the next with `getMore` as it is read.

| Async | Blocking | |
|---|---|---|
| `cur.next(): Task<Result<bson.Document?>>` | `next_blocking` | `while const d = await cur.next()? { ... }`; `None` at the end |
| `cur.to_list(): Task<Result<List<Document>>>` | `to_list_blocking` | Every document left |
| `cur.close()` | `close_blocking` | Tells the server to let go of it (`killCursors`); a cursor read to the end needs none. It takes `cur` |
| `cur.has_more(): bool` | | Whether documents are left, here or on the server |

Read a cursor to the end or close it; otherwise the server keeps it for ten minutes. Dropping a cursor cannot tell the server, since a drop does not wait on the network.

## Errors

Every operation returns a `Result`. When the server answers `ok: 0`, or a write has
`writeErrors` or a `writeConcernError`, the error holds the server's message and its code:

```
insert failed: E11000 duplicate key error collection: shop.people index: name_1 dup key: { name: "Ada" } (code 11000)
noSuchCommand failed: no such command: 'noSuchCommand' (code 59, CommandNotFound)
cannot log in as "ada" on admin: Authentication failed. (code 18, AuthenticationFailed)
```

`mongodb.error_code(e)` reads the code back. Network failures keep `net`'s messages, as in
`cannot connect to 127.0.0.1:27017: Connection refused`, and a time limit that runs out gives
an error `net.is_timeout` recognizes. A reply that is not a valid message, with a bad length,
checksum or BSON, is an error too, and its connection is closed.

## Lower level

These are what the client is made of, for tests and for writing a server.

| | |
|---|---|
| `Message { request_id, response_to, flags, body, sequences }`, `m.to_bytes()` | An OP_MSG: the body (section kind 0) and document sequences (kind 1, `Sequence { name, documents }`); with `CHECKSUM_PRESENT` in `flags`, a CRC-32C ends it |
| `mongodb.decode_message(bytes): Result<Message>` | Checks the length, opcode, flags, sections and checksum |
| `mongodb.message_size(head): Result<i64?>`, `Framer { }` with `push(bytes)`, `next()`, `pending()` | Whole messages from bytes that arrive in pieces |
| `mongodb.crc32c(bytes)` | |
| `mongodb.scram(mechanism, user, password, nonce = ""): Result<Scram>` | `s.client_first()`, `s.client_final(server_first)`, `s.verify(server_final)` |
| `mongodb.saslprep(text): Result<String>` | Prepares a password for SCRAM-SHA-256 (RFC 4013) |

SASLprep maps and removes characters, refuses prohibited ones and wrong mixes of
right-to-left text, as RFC 4013 says. Of its Unicode normalization (NFKC) it does the cases
passwords meet: full-width letters, Roman numerals, ligatures, superscript digits, `ª`, `º`,
and Latin letters followed by a combining accent. Other non-ASCII text is used as given, so a
password whose NFKC form differs in another way must be given already normalized. ASCII
passwords are never changed.

## Not supported

- `mongodb+srv://` URLs, which need DNS SRV and TXT lookups; list the hosts instead.
- Server monitoring: the server is looked for again only when it fails, as above, not watched
  from the side. Retryable reads and writes: the command that met a stepped-down primary
  fails rather than being sent again.
- Sessions and transactions; commands are sent without `lsid`, which standalone servers and
  replica sets accept.
- Compression, client certificates (MONGODB-X509), and the other authentication mechanisms
  (PLAIN, GSSAPI, MONGODB-AWS, MONGODB-OIDC). Load balancers. Unix domain sockets.
- Tailable and change-stream cursors with `awaitData`.

## Tests

`compiler/tests/programs/mongodb_protocol.uni` checks URLs, OP_MSG framing and checksums,
SCRAM against the RFC 7677 example and RFC 5802's exchange with MongoDB's SCRAM-SHA-1 password
digest, and SASLprep. `compiler/tests/programs/mongodb_fake_server.uni` runs the client
against a small server in the same file, which logs it in with SCRAM-SHA-256 and sends each
reply in pieces with a checksum. `compiler/tests/databases/mongodb.uni` runs against a real
server when `UNI_TEST_MONGODB_URL` is set (`cargo test --test databases`); CI starts MongoDB 7
for it. It was also run against MongoDB 8.0 with SCRAM-SHA-256, SCRAM-SHA-1, and TLS.

## Old names

`mongodb.Options` is the old name of `mongodb.Config`; it still works and warns (W0002), and
`uni fix` writes the new one (see [api-guidelines.md](api-guidelines.md)). Fields cannot keep an
old name, so these changed outright, to the names the other database clients use:

| Before | Now |
|---|---|
| `client.options` | `client.config` |
| `username` | `user` |
| `tls: bool`, `tls_allow_invalid_certificates`, `tls_allow_invalid_hostnames` | `tls: net.TlsMode` |
| `tls_ca_file` | `ca_file` |
| `max_pool_size` (100 by default) | `max_connections` (10 by default, as in the other clients) |
| `wait_queue_timeout_ms` | `acquire_timeout_ms` |
| `max_idle_time_ms` | `idle_timeout_ms` |
