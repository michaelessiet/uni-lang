# The TextMate grammar for Uni

`uni.tmLanguage.json` is the one grammar the editor integrations share. Its scope name is
`source.uni`.

| Used by | How |
|---|---|
| VS Code (`editors/vscode`) | a copy in `syntaxes/` |
| JetBrains IDEs (`editors/jetbrains`) | a copy in `uni.tmbundle/syntaxes/` |
| Shiki (`editors/shiki`) | imported as it is |
| GitHub Linguist (`editors/linguist`) | fetched from the repository |
| Sublime Text, TextMate, others | load the JSON file |

After changing the grammar, run `npm run sync-grammar` in `editors/vscode` to update the
copies.

## What it marks

Comments and `///` documentation comments; keywords, as control (`if`, `match`, `return`),
declarations (`fn`, `struct`, `const`) and modifiers (`mut`, `own`, `pub`, `shared`, `weak`,
`async`, `unsafe`); built-in types and capitalised type names; function and method names where
they are declared and called; enum variants in an enum's body, after `Type.` and at the start
of a `match` case; attributes such as `@blocking`; numbers; characters; strings with their
escapes; C strings; `test "name"` blocks; `import` paths; operators.

Inside a string, `{expr}` is highlighted as code, with a format after the last colon
(`{price:.2}`). Braces and strings inside the expression are followed, so
`"{if ok { "yes" } else { "no" }}"` ends where it should. A string that is not closed stops at
the end of its line, as in the compiler.

A keyword after a dot or before a colon is a name, not a keyword: `token.type`,
`Token { type: "name" }`, `fn any(self)`.

The grammar works line by line and does not know types. With the language server running,
its semantic tokens refine these colours.

## Tests

```
npm install
npm test
```

`test/run.js` tokenizes every `.uni` file in `examples/` (without `errors` and `draft`),
`compiler/std/` and `compiler/tests/programs/`, and checks that nothing is left open at the
end of a file. Then it checks the scopes of chosen tokens in fixture lines.
