# Uni for CodeMirror

`codemirror-lang-uni`: Uni language support for CodeMirror 6, and a mode for CodeMirror 5.

The CodeMirror 6 package is a real Lezer grammar (`src/uni.grammar`), not a token stream.
It gives highlighting, indentation, folding, bracket matching, `//` comment toggling,
bracket closing, and completion of keywords, snippets and the names declared in the file.

String interpolation is parsed: in `"{shape.area():.2}"` the expression is code, `:.2` is a
format spec, and braces and strings inside the expression pair up, so
`"{if ok { "yes" } else { "no" }}"` ends where it should. A keyword after a dot or before a
colon is a name (`token.type`, `fn any(self)`, `Token { type: "x" }`).

## Use

Not on npm yet. Build it here and install the folder:

```sh
cd editors/codemirror
npm install
npm run build          # src/parser.js, dist/ and demo/demo.bundle.js
npm install /path/to/uni-lang/editors/codemirror    # in your project
```

```js
import {EditorView, basicSetup} from "codemirror"
import {indentUnit} from "@codemirror/language"
import {uni} from "codemirror-lang-uni"

new EditorView({
  doc: 'fn main() {\n    print("hello")\n}\n',
  extensions: [basicSetup, indentUnit.of("    "), uni()],
  parent: document.body
})
```

Exports: `uni()` (a `LanguageSupport`), `uniLanguage` (the `LRLanguage`), `parser`,
`uniHighlighting`, `uniKeywordCompletion`, `uniLocalCompletion`, `uniKeywords`,
`uniSnippets`. `dist/index.js` is ESM, `dist/index.cjs` CommonJS, `dist/index.d.ts` the types.

`demo/index.html` opens straight from the file system: it loads `demo/demo.bundle.js`,
which is kept in the repository and rebuilt by `npm run build`.

## The language server

CodeMirror runs in a browser and `uni lsp` speaks over stdio, so something must sit
between them: a small server that starts `uni lsp` and passes its messages over a
WebSocket. None is included here. With one running, a client such as
`codemirror-languageserver` (or `@marimo-team/codemirror-languageserver`) connects to it:

```js
import {languageServer} from "codemirror-languageserver"

const lsp = languageServer({
  serverUri: "ws://localhost:3000/uni",   // your bridge to `uni lsp`
  rootUri: "file:///path/to/project",
  documentUri: "file:///path/to/project/main.uni",
  languageId: "uni"
})
// extensions: [basicSetup, uni(), lsp]
```

This is untested here. The completion built into `uni()` is local to the file and can be
left out by using `uniLanguage` instead of `uni()`.

## CodeMirror 5

`legacy/uni-cm5.js` defines the mode `uni` and the MIME type `text/x-uni`:

```html
<script src="codemirror.js"></script>
<script src="uni-cm5.js"></script>
<script>CodeMirror.fromTextArea(area, {mode: "text/x-uni", indentUnit: 4})</script>
```

It is a hand-written tokenizer: interpolation with nested braces, format specs, keywords
as member names, brace indentation. It does not parse, so a keyword used as a field name
is only recognised before a colon, after a dot or after `fn`.

## Test

```sh
npm test
```

builds the parser and the bundles, then: parses every real `.uni` file (`examples/`
without `errors/` and `draft/`, `compiler/std/`, `compiler/tests/programs/`) and fails on
any error node; checks highlight tags on `test/fixture.uni`; creates an `EditorState` and
checks the tree, indentation, folding, bracket matching, comments and completion; runs the
CodeMirror 5 mode with CodeMirror 5's `runMode`. `test/fixture.uni` and `test/files.mjs`
are shared with the tests of the other folders in `editors/`.

## How the grammar deals with context

`src/tokens.js` holds the parts a context-free grammar cannot say:

- a newline ends a statement only where the grammar can end one, and not when the next
  line starts with `.`, `??`, `&&`, `||` or `else`;
- in the header of `if`, `while`, `for` and `match`, a `{` opens the body and never a
  struct literal or a trailing block (`if light == Red { ... }`);
- `<` opens type arguments in an expression only when a `>` followed by `(`, `.` or `{`
  closes them, as in the compiler (`List<List<i64>>.new()`);
- `(` opens a closure's parameters when its `)` is followed by `=>`;
- `>>`, `>=` and `>>=` are single tokens only where an operator can stand.

The grammar accepts a little more than the compiler: declarations and statements may
appear at any level, so that snippets highlight too.
