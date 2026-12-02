import {test} from "node:test"
import assert from "node:assert/strict"
import {createRequire} from "node:module"
import {JSDOM} from "jsdom"
import {uniFiles, fixture, offsetOf} from "../../codemirror/test/files.mjs"
import {register, conf, language} from "../uni.monarch.js"

// The real Monaco Editor (bundled by test/bundle.mjs), with jsdom standing in
// for the browser. `monaco.editor.tokenize` runs the Monarch tokenizer.
const dom = new JSDOM("<!doctype html><html><body></body></html>", {pretendToBeVisual: true})
for (const key of ["window", "document", "navigator", "Node", "Element", "HTMLElement", "MutationObserver",
  "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame", "UIEvent", "MouseEvent", "KeyboardEvent"]) {
  Object.defineProperty(globalThis, key, {value: dom.window[key], configurable: true, writable: true})
}
globalThis.self = dom.window
dom.window.matchMedia = globalThis.matchMedia = () => ({
  matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}
})
const monaco = createRequire(import.meta.url)("./.cache/monaco.cjs")
register(monaco)

// Every token with its offset in the whole text.
function tokenize(text) {
  const out = []
  let lineStart = 0
  const lines = text.split("\n")
  monaco.editor.tokenize(text, "uni").forEach((tokens, n) => {
    tokens.forEach((token, i) => {
      const to = i + 1 < tokens.length ? tokens[i + 1].offset : lines[n].length
      out.push({from: lineStart + token.offset, to: lineStart + to, type: token.type.replace(/\.uni$/, "")})
    })
    lineStart += lines[n].length + 1
  })
  return out
}

const tokens = tokenize(fixture)

function typeOf(token, context) {
  const from = offsetOf(fixture, token, context)
  const found = tokens.find(t => t.from <= from && t.to >= from + token.length)
  assert.ok(found, `${JSON.stringify(token)} is split over several tokens`)
  return found.type
}

test("the language is registered with its configuration", () => {
  assert.ok(monaco.languages.getLanguages().some(lang => lang.id == "uni"))
  assert.equal(conf.comments.lineComment, "//")
  assert.equal(language.tokenPostfix, ".uni")
  const model = monaco.editor.createModel("fn main() {}", undefined, monaco.Uri.file("main.uni"))
  assert.equal(model.getLanguageId(), "uni")
  model.dispose()
})

test("every real .uni file tokenizes, and no line ends inside a string but a multi-line one", () => {
  const files = uniFiles()
  let lines = 0
  for (const file of files) {
    const result = monaco.editor.tokenize(file.text, "uni")
    const source = file.text.split("\n")
    assert.equal(result.length, source.length, file.name)
    result.forEach((line, n) => {
      lines++
      const last = line[line.length - 1]
      if (last && /^string(?!\.quote|\.char)/.test(last.type) && !/\.multiline(\.uni)?$/.test(last.type)) {
        assert.fail(`${file.name}:${n + 1} ends inside a string: ${source[n]}`)
      }
    })
  }
  console.log(`tokenized ${files.length} files (${lines} lines)`)
})

test("keywords, types, functions", () => {
  assert.equal(typeOf("fn", "fn main"), "keyword")
  assert.equal(typeOf("return", "return self"), "keyword")
  assert.equal(typeOf("export", "export fn"), typeOf("pub", "pub fn"))
  assert.equal(typeOf("export", "export fn"), "keyword")
  assert.equal(typeOf("test", 'test "tokens'), "keyword")
  assert.equal(typeOf("main", "fn main"), "function.declaration")
  assert.equal(typeOf("print", "print(token"), "function")
  assert.equal(typeOf("i64", "MAX_SIZE: i64"), "type")
  assert.equal(typeOf("Token", "struct Token"), "type.declaration")
  assert.equal(typeOf("Shape", "T: Shape"), "type")
  assert.equal(typeOf("MAX_SIZE", "const MAX_SIZE"), "constant")
  assert.equal(typeOf("None", "= None"), "constant")
  assert.equal(typeOf("true", "assert true"), "constant")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(typeOf("type", "type: str"), "identifier.field")
  assert.equal(typeOf("type", "self.type"), "variable.property")
  assert.equal(typeOf("type", 'type: "name"'), "identifier.field")
  assert.equal(typeOf("type", "token.type"), "variable.property")
  assert.equal(typeOf("any", "fn any(self"), "function.declaration")
  assert.equal(typeOf("any", "token.any("), "function.method")
})

test("strings, interpolation, escapes", () => {
  assert.equal(typeOf("has area", '"{shape.name()} has area'), "string")
  assert.equal(typeOf("{", "{shape.name()}"), "delimiter.interpolation")
  assert.equal(typeOf("shape", "{shape.name()}"), "identifier")
  assert.equal(typeOf("name", "{shape.name()}"), "function.method")
  assert.equal(typeOf(":.2", "area():.2}"), "string.format")
  assert.equal(typeOf("\\n", '.2}\\n"'), "string.escape")
  assert.equal(typeOf("if", '"{if grid.len'), "keyword")
  assert.equal(typeOf("full", '{ "full" }'), "string")
  assert.equal(typeOf("else", '} else { "empty"'), "keyword")
  assert.equal(typeOf("\\{", "\\{literal"), "string.escape")
  assert.equal(typeOf("literal", "\\{literal"), "string")
  assert.equal(typeOf(":>8", "{MAX_SIZE:>8}"), "string.format")
  assert.equal(typeOf(":5", "{MASK:5}"), "string.format")
  assert.equal(typeOf(":<8.2", "{RATIO:<8.2}"), "string.format")
  assert.equal(typeOf("const", "const path"), "keyword")
  assert.equal(typeOf("/tmp/file", 'c"/tmp/file"'), "string")
  assert.equal(typeOf("'\\n'", "letter = '\\n'"), "string.char")
  assert.equal(typeOf("'\"'", "quote = '\"'"), "string.char")
  assert.equal(typeOf("const", "const double"), "keyword")
})

test("a multi-line string runs to its closing quotes", () => {
  const text = 'const s = """\n    say "hi" to {name}\n    """\nconst after = 1\n'
  const ts = tokenize(text)
  const at = (token, nth = 0) => {
    let from = -1
    for (let i = 0; i <= nth; i++) from = text.indexOf(token, from + 1)
    return ts.find(t => t.from <= from && t.to > from).type
  }
  assert.equal(at('"""'), "string.quote")
  assert.equal(at("say"), "string.multiline")
  assert.equal(at('"hi"'), "string.multiline")
  assert.equal(at("name"), "identifier")
  assert.equal(at('"""', 1), "string.quote")
  assert.equal(at("const", 1), "keyword")
})

test("comments, numbers, attributes", () => {
  assert.equal(typeOf("// Tricky lines"), "comment")
  assert.equal(typeOf("/// A documentation comment."), "comment.doc")
  assert.equal(typeOf("1_000_000"), "number")
  assert.equal(typeOf("0xFF_FF"), "number.hex")
  assert.equal(typeOf("0b1010"), "number.binary")
  assert.equal(typeOf("3.14e-2"), "number.float")
  assert.equal(typeOf("0", "0..10"), "number")
  assert.equal(typeOf("10", "0..10"), "number")
  assert.equal(typeOf("@inline"), "annotation")
})

test("C interop: @export, extern struct, C function pointer types, C struct literals", () => {
  assert.equal(typeOf("@export", '@export("lib_scale")'), "annotation")
  assert.equal(typeOf("lib_scale", '@export("lib_scale")'), "string")
  assert.equal(typeOf("extern", "extern struct Vec2"), "keyword")
  assert.equal(typeOf("Vec2", "extern struct Vec2"), "type.declaration")
  assert.equal(typeOf("extern", "cmp: extern fn"), "keyword")
  assert.equal(typeOf("fn", "cmp: extern fn"), "keyword")
  assert.equal(typeOf("i32", "*void): i32"), "type")
  assert.equal(typeOf("CGRect", "c.CGRect {"), "type")
})
