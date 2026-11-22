# Uni for the Monaco Editor

`uni.monarch.js` holds a Monarch tokenizer (`language`), a language configuration (`conf`:
comments, brackets, auto-closing pairs, indentation) and `register(monaco)`.

## Use

```js
import * as monaco from "monaco-editor"
import {register} from "/path/to/uni-lang/editors/monaco/uni.monarch.js"

register(monaco)
monaco.editor.create(element, {value: source, language: "uni", tabSize: 4, insertSpaces: true})
```

`register` adds the language id `uni` for `.uni` files and returns the disposables of the
tokenizer and the configuration. To do it by hand:

```js
import {conf, language} from "./uni.monarch.js"
monaco.languages.register({id: "uni", extensions: [".uni"]})
monaco.languages.setMonarchTokensProvider("uni", language)
monaco.languages.setLanguageConfiguration("uni", conf)
```

For errors, hover and completion, connect `uni lsp` with `monaco-languageclient` over a
WebSocket bridge; that is not included or tested here.

## What it marks

Keywords, built-in and capitalised types, constants, function declarations and calls,
attributes, numbers, characters, comments and `///` documentation comments, strings with
escapes. `{expr}` in a string is tokenized as code, with nested braces and a format spec
(`{price:.2}`). A keyword after a dot or before a colon is a name.

Monarch works line by line: a string that is not closed ends with its line, except when the
line ends inside an interpolation.

## Test

```sh
npm install
npm test
```

The tests run the real Monaco Editor in Node, with jsdom standing in for the browser
(`test/bundle.mjs` bundles `monaco-editor` once into `test/.cache/`, which is ignored by
git). They register the language, tokenize every real `.uni` file with
`monaco.editor.tokenize`, and check token types on the shared fixture
(`../codemirror/test/fixture.uni`). The language configuration (indentation, auto-closing)
is not exercised: that needs a real editor.
