# Examples

These programs are both the tour of the language and the compiler's
acceptance tests. Every file here must behave exactly as its companion files
say. Run all commands from the repository root.

## Runnable programs

| File | Meaning |
|---|---|
| `NN_name.uni` | The program (or `NN_name/`, a program of several files started at its `main.uni`) |
| `NN_name.out` | Exact standard output of `uni run examples/NN_name.uni` |
| `NN_name.err` | When present: exact standard error, and the program exits with status 1 |
| `NN_name.test.out` | When present: exact output of `uni test examples/NN_name.uni` |

| Program | Shows |
|---|---|
| `01_hello` | Printing and string interpolation |
| `02_bindings` | `const`, `var`, top-level constants, `as`, format specs |
| `03_control_flow` | `if`, `while`, `for`, ranges, `break`, `continue` |
| `04_functions` | Default and named arguments, tuples, recursion |
| `05_structs` | Fields, methods, `mut self`, defaults |
| `06_enums_match` | Enums with and without payloads, `match` |
| `07_optionals` | `T?`, `??`, `if const`, `?` |
| `08_errors` | `Result`, `?`, custom error types, a failing `main` |
| `09_collections` | `List`, `Map`, `Set` |
| `10_strings` | Text, slices, splitting, formatting |
| `11_ownership` | Owners, moves, `own`, `mut`, `.copy()` |
| `12_views` | Views, slices, returned views |
| `13_shared` | `shared`, `shared mut`, `weak` |
| `14_closures` | Closures, trailing blocks, iterator chains |
| `15_generics_interfaces` | Generics, interfaces, `any` |
| `16_unsafe` | Raw pointers, `alloc`/`free`, `Arena` |
| `17_c_interop` | C headers, `extern fn`, C strings |
| `18_reorder` | The `@reorder` attribute |
| `19_tests` | `test` blocks |
| `20_calculator` | A complete small program: parser, tree, evaluator |
| `21_async` | `async fn`, `await`, `spawn`, `time.sleep`, cancellation |
| `22_files` | `fs`, `os.env`, `process`, `defer` for cleanup |
| `23_modules/` | A program in several files: `import`, `pub`, `uni.toml` |
| `24_notes_service/` | The end-to-end test: an HTTP service with a router, middleware, signed-cookie sessions, a JSON API, WebSocket live updates, static files and notes kept in SQLite, driven by a scripted client; `test` blocks in its modules |
| `26_snip/` | A note taker for the terminal, after [Snip](https://snip-notes.vercel.app/): colour when writing to a terminal, notes in a JSON file, `$EDITOR`, search with highlights, tags, pins, markdown drawn in the terminal and an interactive shell. With no arguments it plays a scripted tour, which is what `26_snip.out` holds |
| `27_lens/` | A CSV viewer for the terminal, after [csvlens](https://github.com/ys-l/csvlens): a CSV parser (quotes, line breaks in cells, separator detection), raw keys read from `/dev/tty`, find with highlights, row and column filters, sorting, frozen columns, marks, and a screen drawn by a `View` that knows nothing of terminals. Piped to a file it prints the table; with nothing to read it plays a scripted tour, which is what `27_lens.out` holds |
| `28_notes` | A markdown note taker in a window: a folder of `.md` files listed and searched on the left, edited in an `Editor` (a `ui.editor` buffer, with carets, undo and line commands) in the middle, and read through `ui.markdown` on the right, where ticking a task edits the text. Saves are `Effect`s that write on a worker thread. With a folder it opens a window; with no arguments it plays a headless tour, which is what `28_notes.out` holds |
| `29_activity` | A calm Activity Monitor for macOS: each app is one row with every process macOS holds it responsible for (Brave Browser with all its helpers), with its icon, a `Sparkline` of its recent processor time, and its memory; `Chart`s of the processors, memory, network and disk over the last sixty samples; search by name, by letters in order, with a typo, or by process id; Quit and Force Quit; and loading, no-results and error states (a banner with Try Again). Samples are taken every 2 seconds (or 1 or 5, from the toolbar) on a worker thread through an `Effect`, and nothing is drawn between them. With `--window` it watches this Mac; with no arguments it plays a headless tour on made-up samples, which is what `29_activity.out` holds |
| `30_assets` | Files in an `assets` folder, used by their path: `assets.text("welcome.txt")`, `assets.read("badge.png")`, `ui.asset("badge.png")` in an `Image`, and `assets.read_named` for a path made while running. The written-out paths are checked when compiling. With `--window` it opens the card; with no arguments it prints what it read and where the card puts the pictures |
| `31_pilot/` | A voice agent that runs a Mac with a model on the Mac: it reads the front window through the Accessibility API, has a local model (LM Studio or oMLX) stream a short plan of actions, runs each line as it arrives, and asks the model again only with what changed on the screen; commands that worked are saved and replayed without the model, and anything that sends, deletes or pays waits for a yes. Voice through sox and whisper.cpp, replies through `say`, and a menu bar item whose agent runs on a worker thread. With no arguments it plays a tour on a made-up Mac with a scripted model, which is what `31_pilot.out` holds; `31_pilot/README.md` has the steps to try it on a Mac |

## The benchmark

`26_live_reload.uni` is written to be edited while it runs: `uni dev
examples/26_live_reload.uni 1000 500`, then change it and save.

`25_csv_benchmark.uni` tests speed and memory: it writes a CSV file of random
rows (50 MB unless told otherwise), reads it back, and sums, groups, sorts
and computes Fibonacci numbers over it, timing each phase and reporting the
most memory held at once.

```
uni run --release examples/25_csv_benchmark.uni          # 50 MB, with timings
uni run --release examples/25_csv_benchmark.uni 200      # 200 MB
python3 bench/csv/run.py                                 # against C, Rust, Go and Python
```

The data comes from a fixed seed, so the results are the same on every run.
`25_csv_benchmark.out` is the exact output of
`uni run examples/25_csv_benchmark.uni 2 quiet` (2 MB, results only), which
the tests check in debug and release builds. [bench/csv](../bench/csv/README.md)
has the same program in four other languages and the comparison.

## Programs that must not compile

Each `errors/NAME.uni` contains exactly one mistake.

| File | Meaning |
|---|---|
| `errors/NAME.expected` | Exact standard error of `uni check examples/errors/NAME.uni` |
| `errors/NAME.json` | The object printed by `uni check --json examples/errors/NAME.uni`, pretty-printed here; compare after parsing |

Applying a fix's edits to the file must make it compile.

## Drafts

Programs for directions that are still being designed live with their proposals, as
[docs/proposals/ui/](../docs/proposals/ui/) does for user interfaces. They are not expected
to compile: the user interface ones are written in syntax the compiler does not have yet, and say
so at their top.
