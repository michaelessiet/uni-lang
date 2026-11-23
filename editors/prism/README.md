# Uni for Prism

`prism-uni.js` is a Prism language component: it adds `Prism.languages.uni`.

## Use

In a page, load it after Prism:

```html
<script src="prism.js"></script>
<script src="prism-uni.js"></script>
<pre><code class="language-uni">fn main() { print("hello") }</code></pre>
```

In Node:

```js
const Prism = require("prismjs")
global.Prism = Prism
require("/path/to/uni-lang/editors/prism/prism-uni.js")
const html = Prism.highlight(source, Prism.languages.uni, "uni")
```

## What it marks

Comments, strings with escapes, C strings, characters, attributes, keywords, booleans,
constants, built-in types, type names, function definitions and calls, numbers, operators.
`{expr}` in a string is an `interpolation` token whose expression is highlighted as code,
with a `format-spec`. A keyword after a dot is a `property` or `method`; before a colon it
is a `field-name`.

Prism finds a string with one regular expression, so braces inside an interpolation are
followed three levels deep, and a string inside an interpolation cannot itself hold an
interpolation with a string in it.

## Test

```sh
npm install
npm test
```

tokenizes every real `.uni` file (text unchanged) and checks token types on the shared
fixture (`../codemirror/test/fixture.uni`).
