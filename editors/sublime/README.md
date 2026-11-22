# Uni for Sublime Text, bat and syntect

| File | Does |
|---|---|
| `Uni.sublime-syntax` | Highlighting, scope `source.uni`, for `.uni` files |
| `Comments.tmPreferences` | `//` for the comment commands |
| `Uni.sublime-settings` | Four spaces |
| `Uni.sublime-build` | Build with `uni run`, variants `uni check` and `uni test`; errors are clickable |

## Sublime Text

Copy this folder to `Packages/Uni` (Preferences, Browse Packages), without `test/`.

For the language server, install the LSP package and add to its settings
(Preferences, Package Settings, LSP, Settings):

```json
{
    "clients": {
        "uni": {
            "enabled": true,
            "command": ["uni", "lsp"],
            "selector": "source.uni"
        }
    }
}
```

## bat

`bat` (and `delta`, and other tools built on `syntect`) read the same file:

```sh
mkdir -p "$(bat --config-dir)/syntaxes"
cp Uni.sublime-syntax "$(bat --config-dir)/syntaxes/"
bat cache --build
bat main.uni
```

## What it marks

Comments, keywords by kind, built-in types, type names, constants, function names where
they are declared and called, attributes, numbers by base, characters, operators, strings
with escapes. `{expr}` in a string is `meta.interpolation.uni` with the string scope
cleared, so the expression is coloured as code; braces inside it pair up and a format spec
is `constant.other.placeholder.uni`. A keyword after a dot or before a colon is
`variable.other.member.uni`. A string ends with its line.

## Test

```sh
pip install pyyaml onigurumacffi
python test/test_syntax.py
```

- Always: the YAML structure, and that every context it names exists.
- With `onigurumacffi`: every pattern compiles under Oniguruma.
- With `bat` on the PATH (or in `$BAT`): syntect compiles the syntax, every real `.uni`
  file is highlighted, and tokens of the shared fixture get the colours they should.
- With syntect's `syntest` (`cargo install syntect --example syntest`, on the PATH or in
  `$SYNTEST`): the scope assertions of `test/syntax_test_uni.uni`.

All four were run here (bat 0.24, syntect 5.3). Not run: Sublime Text itself, so its own
regex engine, the build system, the settings and the comment preferences are unverified.
`test/syntax_test_uni.uni` is in Sublime Text's syntax test format and can be run there
(Build With: Syntax Tests) once the package is installed.
