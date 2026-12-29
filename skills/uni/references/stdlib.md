# Uni standard library modules

`import NAME` brings a module in; the ones marked experimental need `@experimental import NAME`.
Built-in types (`str`, `String`, `List`, `Map`, `Set`, optionals, `Result`, `Task`, `Mutex`,
`Channel`) need no import.

Full documentation for a module: `docs/std/NAME.md` in the uni-lang repository, or
`/std/NAME.md` on the docs site. Every signature: `/std-api.json` on the docs site, or
`uni doc --std --format json -o DIR`.

| Module | For |
|---|---|
| built-in types | Methods of `str`, `String`, `List`, `Map`, `Set`, optionals, `Result`, `Task`, `Mutex`, `RwLock`, `Atomic` and `Channel`, and `select` (no import) |
| `io` | Standard input and output |
| `fs` | Files and directories |
| `file` | Files held open: streaming reads and writes, buffered lines, seeking, locks, file details, temporary files, copying and removing trees |
| `path` | Joining, normalizing and taking apart paths; relative paths; globs; walking a directory tree |
| `os` | Command-line arguments, environment variables, the current directory, exiting |
| `process` | Running other programs, with pipes, environment and working folder |
| `signal` | `SIGINT`, `SIGTERM` and other signals, for stopping cleanly (experimental) |
| `watch` | Watching files and folders for changes, with inotify and FSEvents (experimental) |
| `ignore` | `.gitignore` rules, and walking a tree without what they leave out (experimental) |
| `diff` | Unified diffs as git writes them: files, hunks and lines, read and written back; texts compared by lines, words or characters (experimental) |
| `fuzzy` | Fuzzy matching of what is typed against names and paths, as file finders rank them (experimental) |
| `treesitter` | tree-sitter: parsing code with grammars, reparsing after edits, and queries such as highlights (experimental) |
| `layout` | Flexbox layout of a tree of boxes, as CSS and Yoga lay them out, for user interfaces (experimental) |
| `font` | Fonts from files and memory, text shaping with HarfBuzz, glyphs rendered with FreeType and packed into atlases, for user interfaces (experimental) |
| `unicode` | Grapheme clusters, words, sentences and line breaks; the bidirectional algorithm; script runs; character properties (experimental) |
| `text` | Paragraphs of rich text laid out in lines with fonts, bidirectional order and wrapping; hit-testing, carets and selections (experimental) |
| `image` | Images as RGBA pixels; PNG encoding and decoding in Uni; comparing images for pixel tests (experimental) |
| `assets` | The files of the project's `assets` folder, by their path: checked when compiling, read from the folder by `uni run`, put into the program by `uni build` (experimental) |
| `vector` | Paths, transforms and SVG path data, tessellated into antialiased triangles for the GPU or drawn into images (experimental) |
| `ui`, `ui.testing`, `ui.gpu`, `ui.editor`, `ui.markdown`, `ui.term` | User interfaces as components, with real text, drawn with the GPU, headless or in a window on macOS, and their tests; a code editor over a rope, Markdown, and a terminal (experimental) |
| `apple` | Apple's frameworks as Objective-C classes: Foundation, AppKit, QuartzCore and Metal (experimental) |
| `math` | Square roots, powers, trigonometry, rounding, min, max, clamp and constants |
| `time` | Sleeping and a monotonic clock |
| `random` | Random numbers, from the operating system or from a seed |
| `date` | Calendar dates and times: ISO 8601, `strftime` patterns, RFC 2822 and HTTP dates, IANA time zones |
| `uuid` | UUIDs: random (v4), time-ordered (v7) and name-based (v5) |
| `encoding` | Base64 and hexadecimal |
| `crypto` | SHA-256, SHA-1, HMAC-SHA256, secure random bytes, constant-time comparison |
| `hash` | Fast hashes that are not for security: FNV-1a, xxHash64, CRC-32, CRC-32C, consistent hashing |
| `json` | Reading and writing JSON |
| `toml` | Reading and writing TOML configuration |
| `csv` | Reading and writing CSV, from text, files or pieces as they arrive |
| `url` | Parsing, building and resolving URLs; query strings; percent-encoding |
| `net` | TCP connections and servers, with TLS |
| `sync` | `Semaphore` and `WaitGroup`, beside the built-in `Mutex`, `RwLock`, `Atomic` and `Channel` (experimental) |
| `http` | HTTP servers with a router, HTTP clients, WebSockets |
| `compress` | gzip, zlib and deflate, at once or streaming |
| `sqlite` | SQLite databases |
| `postgres` | PostgreSQL databases over the network, with a connection pool and TLS |
| `mysql` | MySQL and MariaDB databases over the network, with a connection pool and TLS |
| `sql` | What SQL databases share: values, rows, transactions, and the `Database` interface drivers implement |
| `redis` | A Redis client, with a pool, pipelines, transactions and publish and subscribe |
| `bson` | BSON documents, ObjectIds and Extended JSON, as MongoDB uses them |
| `mongodb` | A MongoDB client, with SCRAM logins, TLS, cursors and a connection pool (experimental) |
| `regex` | Regular expressions |
| `args` | Parsing command-line options |
| `log` | Logging with levels |
| `template` | Text and HTML templates over JSON values (experimental) |

Rules that hold across the library:

- Anything that waits on the operating system (files, standard input, other programs, sleeping)
  is `@blocking`, and an async function cannot call it.
- In `net`, `http`, `process`, `sqlite`, `sql`, `postgres`, `mysql`, `redis`, `mongodb`,
  `signal`, `sync` and `watch`, a function without a suffix is for async code and returns a
  task to `await`; the same name with `_blocking` waits on the current thread.
- Anything that can fail returns a `Result`, and the error message names the operation, the
  path and the reason.
- Times are in milliseconds.
