# Uni for the Ace editor

`mode-uni.js` is an Ace mode in the format of `ace-builds`: it defines `ace/mode/uni`
(highlighting, `//` comments, indentation after an opening bracket, outdenting a closing
one, bracket folding).

## Use

Load it after Ace:

```html
<script src="ace.js"></script>
<script src="mode-uni.js"></script>
<script>
  const editor = ace.edit("editor", {tabSize: 4, useSoftTabs: true})
  editor.session.setMode("ace/mode/uni")
</script>
```

Or put the file next to Ace's own `mode-*.js` files, where `setMode("ace/mode/uni")` finds
it by itself.

## What it marks

Keywords, constants, built-in types, type names, function declarations and calls,
attributes, numbers, characters, comments, strings with escapes. `{expr}` in a string is
tokenized as code, with nested braces and a format spec. A keyword after a dot or before a
colon is a name. A string ends with its line.

## Test

```sh
npm install
npm test
```

runs the real Ace (`ace-builds`) in Node with jsdom standing in for the browser: loads the
mode, tokenizes every real `.uni` file and checks that every line ends back in code,
checks token types on the shared fixture (`../codemirror/test/fixture.uni`), and checks
folding and outdenting on an edit session. Not tried in a browser.
