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
| `24_notes_service/` | The end-to-end test: an HTTP service with a router, middleware, signed-cookie sessions, a JSON API, WebSocket live updates, static files and a store saved to disk, driven by a scripted client; `test` blocks in its modules |

## Programs that must not compile

Each `errors/NAME.uni` contains exactly one mistake.

| File | Meaning |
|---|---|
| `errors/NAME.expected` | Exact standard error of `uni check examples/errors/NAME.uni` |
| `errors/NAME.json` | The object printed by `uni check --json examples/errors/NAME.uni`, pretty-printed here; compare after parsing |

Applying a fix's edits to the file must make it compile.

## Drafts

`draft/` holds programs for parts of the language that are still being
designed (user interfaces) or that need the standard library (networking).
They are not expected to compile yet.
