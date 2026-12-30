# The standard library

Every module is part of the compiler: there is nothing to install, and `import NAME` makes
it available. Some modules are built into the compiler and call the C runtime directly;
the rest are ordinary Uni source in [`compiler/std/`](../../compiler/std), built into the
`uni` executable. Both kinds are imported and used the same way.

```uni
import fs
import json

fn main(): Result<void> {
    const v = json.parse("[1, 2, 3]")?
    print(v.len())
    print(fs.exists("/"))
}
```

The rules that hold across the library, in full in [api-guidelines.md](api-guidelines.md):

- Anything that waits on the operating system (files, standard input, other programs,
  sleeping) is `@blocking`. An async function cannot call it; see
  [the guide](../guide/getting-started.md#11-async-and-threads).
- In `net`, `http`, `process`, `sqlite`, `sql`, `postgres`, `mysql`, `redis`, `mongodb`, `signal`, `sync` and `watch`, a function without a suffix is for async code
  and returns a task to `await`; the same name with `_blocking` waits on the current thread instead.
- Anything that can fail returns a `Result`. The error's `message` names the operation, the
  path and the reason: `cannot read "notes.txt": No such file or directory`.
- Times are in milliseconds. A time limit of 0 means none.

## Modules

| Module | For |
|---|---|
| [built-in types](builtins.md) | Methods of `str`, `String`, `List`, `Map`, `Set`, optionals, `Result`, `Task`, `Mutex`, `RwLock`, `Atomic` and `Channel`, and `select` (no import) |
| [`io`](io.md) | Standard input and output |
| [`fs`](fs.md) | Files and directories |
| [`file`](file.md) | Files held open: streaming reads and writes, buffered lines, seeking, locks, file details, temporary files, copying and removing trees |
| [`path`](path.md) | Joining, normalizing and taking apart paths; relative paths; globs; walking a directory tree |
| [`os`](os.md) | Command-line arguments, environment variables, the current directory, exiting |
| [`process`](process.md) | Running other programs, with pipes, environment and working folder |
| [`signal`](signal.md) | `SIGINT`, `SIGTERM` and other signals, for stopping cleanly (experimental) |
| [`watch`](watch.md) | Watching files and folders for changes, with inotify and FSEvents (experimental) |
| [`ignore`](ignore.md) | `.gitignore` rules, and walking a tree without what they leave out (experimental) |
| [`diff`](diff.md) | Unified diffs as git writes them: files, hunks and lines, read and written back; texts compared by lines, words or characters (experimental) |
| [`fuzzy`](fuzzy.md) | Fuzzy matching of what is typed against names and paths, as file finders rank them (experimental) |
| [`protobuf`](protobuf.md) | Protocol Buffers' wire format: messages written and read field by field (experimental) |
| [`grpc`](grpc.md) | gRPC over HTTP/2, in the clear or with TLS: unary calls and calls that stream either way or both, and a server that answers them (experimental) |
| [`treesitter`](treesitter.md) | tree-sitter: parsing code with grammars, reparsing after edits, and queries such as highlights (experimental) |
| [`layout`](layout.md) | Flexbox layout of a tree of boxes, as CSS and Yoga lay them out, for user interfaces (experimental) |
| [`font`](font.md) | Fonts from files and memory, text shaping with HarfBuzz, glyphs rendered with FreeType and packed into atlases, for user interfaces (experimental) |
| [`unicode`](unicode.md) | Grapheme clusters, words, sentences and line breaks; the bidirectional algorithm; script runs; character properties (experimental) |
| [`text`](text.md) | Paragraphs of rich text laid out in lines with fonts, bidirectional order and wrapping; hit-testing, carets and selections (experimental) |
| [`image`](image.md) | Images as RGBA pixels; PNG and GIF encoding, and PNG, JPEG, GIF, WebP, ICO and BMP decoding, in Uni; comparing images for pixel tests (experimental) |
| [`assets`](assets.md) | The files of the project's `assets` folder, by their path: checked when compiling, read from the folder by `uni run`, put into the program by `uni build` (experimental) |
| [`vector`](vector.md) | Paths, transforms and SVG path data, tessellated into antialiased triangles for the GPU or drawn into images (experimental) |
| [`ui`](ui.md), `ui.testing`, `ui.gpu`, `ui.editor`, `ui.markdown`, `ui.term` | User interfaces as components, with real text, drawn with the GPU, headless or in a window on macOS, and their tests; a code editor over a rope, Markdown, and a terminal (experimental) |
| [`apple`](apple.md) | Apple's frameworks as Objective-C classes: Foundation, AppKit, QuartzCore and Metal (experimental) |
| [`accessibility`](accessibility.md) | Other apps' windows on macOS through the Accessibility API: their elements read as a tree, pressed, focused and typed into (experimental) |
| [`input`](input.md) | Synthetic mouse and keyboard input on macOS: clicks, drags, scrolls, shortcuts and typed text, posted as if the person did them (experimental) |
| [`screen`](screen.md) | The windows open on macOS, and pictures of a window or the display through ScreenCaptureKit, for apps whose content the Accessibility API cannot read (experimental) |
| [`math`](math.md) | Square roots, powers, trigonometry, rounding, min, max, clamp and constants |
| [`time`](time.md) | Sleeping and a monotonic clock |
| [`random`](random.md) | Random numbers, from the operating system or from a seed |
| [`date`](date.md) | Calendar dates and times: ISO 8601, `strftime` patterns, RFC 2822 and HTTP dates, IANA time zones |
| [`uuid`](uuid.md) | UUIDs: random (v4), time-ordered (v7) and name-based (v5) |
| [`encoding`](encoding.md) | Base64 and hexadecimal |
| [`crypto`](crypto.md) | SHA-256, SHA-1, HMAC-SHA256, secure random bytes, constant-time comparison |
| [`hash`](hash.md) | Fast hashes that are not for security: FNV-1a, xxHash64, CRC-32, CRC-32C, consistent hashing |
| [`json`](json.md) | Reading and writing JSON |
| [`jsonschema`](jsonschema.md) | Uni types made from a JSON Schema, with their JSON decoders and encoders, written out ahead of time (experimental) |
| [`toml`](toml.md) | Reading and writing TOML configuration |
| [`csv`](csv.md) | Reading and writing CSV, from text, files or pieces as they arrive |
| [`url`](url.md) | Parsing, building and resolving URLs; query strings; percent-encoding |
| [`net`](net.md) | TCP connections and servers, with TLS |
| [`sync`](sync.md) | `Semaphore` and `WaitGroup`, beside the built-in `Mutex`, `RwLock`, `Atomic` and `Channel` (experimental) |
| [`http`](http.md) | HTTP servers with a router, HTTP clients, WebSockets |
| [`compress`](compress.md) | gzip, zlib and deflate, at once or streaming |
| [`sqlite`](sqlite.md) | SQLite databases |
| [`postgres`](postgres.md) | PostgreSQL databases over the network, with a connection pool and TLS |
| [`mysql`](mysql.md) | MySQL and MariaDB databases over the network, with a connection pool and TLS |
| [`sql`](sql.md) | What SQL databases share: values, rows, transactions, and the `Database` interface drivers implement |
| [`redis`](redis.md) | A Redis client, with a pool, pipelines, transactions and publish and subscribe |
| [`bson`](bson.md) | BSON documents, ObjectIds and Extended JSON, as MongoDB uses them |
| [`mongodb`](mongodb.md) | A MongoDB client, with SCRAM logins, TLS, cursors and a connection pool (experimental) |
| [`regex`](regex.md) | Regular expressions |
| [`args`](args.md) | Parsing command-line options |
| [`log`](log.md) | Logging with levels |
| [`template`](template.md) | Text and HTML templates over JSON values (experimental) |
| [`testing`](testing.md) | `testing.skip(why)`: ends a test that can't check anything here, so that it isn't counted as passed (experimental) |
| `dev` | Hooks for live reload: `dev.keep(value)` and `dev.checkpoint()`; see [live reload](../live-reload.md) and SPEC.md section 19 (experimental) |

Modules marked experimental may still change in a minor release, and warn where they are
imported unless accepted ([docs/stability.md](../stability.md)); so does `bench`, for
`uni bench`.

`sys` is internal: it is how the modules written in Uni reach the operating system, and
only they may import it.

What the library does not have yet, and in what order it is coming, is in the
[roadmap](roadmap.md).

## Where each module comes from

- `math`, `os`, `time`, `io`, `fs`, `testing` and `dev` are built into the checker
  (`std_fn` and its neighbours in `compiler/src/check.rs`) and call C functions in the
  runtime headers (`compiler/src/runtime_std.h`, `runtime_async.h`).
- `random`, `date`, `json`, `encoding`, `crypto`, `regex`, `args`, `log`, `template`,
  `compress`, `process`, `net`, `http`, `sqlite`, `sql`, `postgres`, `mysql`, `redis`, `bson`, `mongodb`,
  `file`, `path`, `url`, `signal`, `csv`, `toml`, `uuid`, `sync`, `hash` and `watch` are Uni files in
  `compiler/std/`. Their source is the best reference after these pages; go to definition
  in an editor opens it.
