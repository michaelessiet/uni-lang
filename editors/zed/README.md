# Uni for Zed

Syntax highlighting, brackets, indentation, outline, text objects, run buttons for `fn main` and
`test "..."` blocks, and the `uni lsp` language server: diagnostics, quick fixes, completion,
hover, signature help, go to definition, type definition and implementation, references,
highlights, rename, inlay hints, semantic tokens, symbols and formatting. Zed reads what the
server can do when it starts, so the extension configures nothing for these. Zed shows no code
lenses; its run buttons (from `runnables.scm` and `tasks.json`) run `main` and each test
instead.

## Install

The extension is not in Zed's registry yet; install it as a dev extension.

1. Install Rust with [rustup](https://rustup.rs) (Zed compiles the extension to WebAssembly) and
   put `uni` on your `PATH`.
2. Set the grammar's commit. Zed downloads the grammar from a git repository at one commit, so
   `rev` in `extension.toml` must be the full hash of a commit that contains
   `editors/tree-sitter-uni`:

   ```sh
   git rev-parse HEAD        # in a checkout whose HEAD is pushed to GitHub
   ```

   ```toml
   [grammars.uni]
   repository = "https://github.com/michaelessiet/uni-lang"
   rev = "<that hash>"
   path = "editors/tree-sitter-uni"
   ```

   To try a grammar that is not pushed, point `repository` at the local checkout
   (`repository = "file:///path/to/uni-lang"`) and use a local commit's hash.
3. In Zed open the command palette, run **zed: install dev extension** and choose this folder
   (`editors/zed`).
4. Open a `.uni` file. If something fails, **zed: open log** shows why.

After changing the extension run **zed: rebuild dev extension** from the Extensions page.

## Settings

The server is found with `which uni` in the project's environment. To use another binary:

```json
{
  "lsp": {
    "uni": {
      "binary": { "path": "/path/to/uni", "arguments": ["lsp"] }
    }
  }
}
```

Format on save uses the language server:

```json
{ "languages": { "Uni": { "format_on_save": "on" } } }
```

## Files

| Path | Purpose |
|---|---|
| `extension.toml` | The extension, its grammar and its language server |
| `src/lib.rs` | Starts `uni lsp` |
| `languages/uni/config.toml` | Comments, brackets, tab size |
| `languages/uni/highlights.scm` | Generated from `../tree-sitter-uni/queries/highlights.scm` (`npm run sync-queries` there) |
| `languages/uni/{brackets,indents,outline,textobjects,injections}.scm` | Editor features |
| `languages/uni/runnables.scm`, `tasks.json` | `uni run FILE` beside `fn main`, `uni test --filter NAME FILE` beside a test |

Check the extension's code without Zed:

```sh
rustup target add wasm32-wasip1
cargo check --target wasm32-wasip1
```
