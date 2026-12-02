# Uni for Helix

Written for Helix 25.07 or newer. In `highlights.scm` general patterns come first and later
patterns win, which is the order Helix uses since 25.07; older releases let the first match win
and would show most names as plain variables.

## Install

1. Put `uni` on your `PATH` (the language server is `uni lsp`).
2. Append `languages.toml` from this folder to `~/.config/helix/languages.toml` and set `rev` in
   the `[[grammar]]` entry to a commit of the repository:

   ```sh
   cat editors/helix/languages.toml >> ~/.config/helix/languages.toml
   git rev-parse HEAD        # the hash for `rev`
   ```

   With a local checkout you can use `source = { path = "/path/to/uni-lang/editors/tree-sitter-uni" }`
   instead.
3. Fetch and build the grammar:

   ```sh
   hx --grammar fetch && hx --grammar build
   ```

4. Copy the queries into Helix's runtime folder:

   ```sh
   mkdir -p ~/.config/helix/runtime/queries/uni
   cp editors/helix/queries/uni/*.scm ~/.config/helix/runtime/queries/uni/
   ```

5. Check: `hx --health uni` should show the language server and the queries as found.

## What the server gives

Helix finds out what `uni lsp` can do when it starts; nothing more is configured. Go to
definition (`gd`), type definition (`gy`), implementation (`gi`: from an interface to the
types and methods that implement it, and back), references (`gr`), the other uses of the name under
the cursor (`space h`), rename (`space r`), code actions (`space a`: quick fixes, and adding missing
match arms or interface methods), hover (`space k`), completion, signature help, inlay hints,
symbols (`space s`, `space S`) and formatting. Helix does not show code lenses or the call
hierarchy; `uni run` and `uni test --filter NAME FILE` do from the shell what the lenses do
elsewhere.

## Notes

- **Formatting.** `uni fmt` rewrites files and does not read standard input, so no `formatter`
  is configured. `:format` and format on save use the language server.
- `highlights.scm` is generated from `../tree-sitter-uni/queries/highlights.scm`
  (`npm run sync-queries` in that folder). The other query files are written for Helix:
  `indents.scm`, `textobjects.scm` (functions, types, parameters, comments, tests, entries),
  `locals.scm`, `injections.scm`, `tags.scm`.
