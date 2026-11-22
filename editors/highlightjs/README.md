# Uni for highlight.js

`uni.js` is a highlight.js (version 11) language definition.

## Use

```js
import hljs from "highlight.js/lib/core"
import uni from "/path/to/uni-lang/editors/highlightjs/uni.js"

hljs.registerLanguage("uni", uni)
const html = hljs.highlight(source, {language: "uni"}).value
```

`uni.js` is an ES module. `npm run build` writes two more forms into `dist/` (kept in the
repository): `dist/uni.cjs` for `require`, and `dist/uni.browser.js`, a plain script that
registers itself with a global `hljs`:

```html
<script src="highlight.min.js"></script>
<script src="uni.browser.js"></script>
<pre><code class="language-uni">fn main() { print("hello") }</code></pre>
<script>hljs.highlightAll()</script>
```

## What it marks

Keywords, literals, built-in types, type and function names where they are declared,
calls, constants, attributes, numbers, characters, comments, strings with escapes.
`{expr}` in a string is a `subst` mode holding code, with nested braces and a format spec.
A keyword after a dot or before a colon is not marked as a keyword.

Name the language (`language-uni`). Auto-detection is a guess: among highlight.js's common
languages it picks Uni for about three quarters of the real files, and with all 190
languages loaded it is unreliable.

## Test

```sh
npm install
npm test
```

highlights every real `.uni` file (no illegal match, text unchanged), checks classes on the
shared fixture (`../codemirror/test/fixture.uni`), loads the CommonJS build, and runs
auto-detection against `highlight.js/lib/common`.
