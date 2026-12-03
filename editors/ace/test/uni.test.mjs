import {test} from "node:test"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRequire} from "node:module"
import {JSDOM} from "jsdom"
import {uniFiles, fixture, offsetOf} from "../../codemirror/test/files.mjs"

// The real Ace (ace-builds), with jsdom standing in for the browser.
const dom = new JSDOM("<!doctype html><html><body></body></html>", {pretendToBeVisual: true})
for (const key of ["window", "document", "navigator"]) {
  Object.defineProperty(globalThis, key, {value: dom.window[key], configurable: true, writable: true})
}
const require = createRequire(import.meta.url)
const ace = require("ace-builds/src-noconflict/ace.js")
new Function("ace", readFileSync(new URL("../mode-uni.js", import.meta.url), "utf8"))(ace)

const {Mode} = ace.require("ace/mode/uni")
const mode = new Mode()
const tokenizer = mode.getTokenizer()

// Every token with its offset in the whole text, and the state after each line.
function tokenize(text) {
  const out = [], states = []
  let state = "start", lineStart = 0
  for (const line of text.split("\n")) {
    const result = tokenizer.getLineTokens(line, state)
    let pos = lineStart
    for (const token of result.tokens) {
      out.push({from: pos, to: pos + token.value.length, type: token.type, value: token.value})
      pos += token.value.length
    }
    assert.equal(pos - lineStart, line.length)
    state = result.state
    states.push(state)
    lineStart += line.length + 1
  }
  return {tokens: out, states}
}

const {tokens} = tokenize(fixture)

function typeOf(token, context) {
  const from = offsetOf(fixture, token, context)
  const found = tokens.find(t => t.from <= from && t.to >= from + token.length)
  assert.ok(found, `${JSON.stringify(token)} is split over several tokens`)
  return found.type
}

test("the mode loads", () => {
  assert.equal(mode.$id, "ace/mode/uni")
  assert.equal(mode.lineCommentStart, "//")
  assert.equal(mode.getNextLineIndent("start", "fn main() {", "    "), "    ")
  assert.equal(mode.getNextLineIndent("start", "    go()", "    "), "    ")
})

test("an edit session uses the mode", () => {
  const session = ace.createEditSession("fn main() {}\n", mode)
  assert.equal(session.getMode().$id, "ace/mode/uni")
  assert.equal(session.getTokens(0)[0].type, "keyword")
  // Folding, and outdenting a closing brace.
  const doc = ace.createEditSession("fn main() {\n    go()\n        }\n", mode)
  assert.equal(doc.getFoldWidget(0), "start")
  const range = doc.getFoldWidgetRange(0)
  assert.deepEqual([range.start.row, range.end.row], [0, 2])
  assert.ok(mode.checkOutdent("start", "    ", "}"))
  mode.autoOutdent("start", doc, 2)
  assert.equal(doc.getLine(2), "}")
})

test("every real .uni file tokenizes, and every line ends in code or in a multi-line string", () => {
  const files = uniFiles()
  for (const file of files) {
    const {states} = tokenize(file.text)
    const bad = states.findIndex(s => !/^(start|multiline)$/.test(Array.isArray(s) ? s[0] : s))
    assert.equal(bad, -1, `${file.name}:${bad + 1} ends in state ${JSON.stringify(states[bad])}`)
  }
  console.log(`tokenized ${files.length} files`)
})

test("a multi-line string runs to its closing quotes", () => {
  const text = 'const s = """\n    say "hi" to {name}\n    """\nconst after = 1'
  const {tokens: ts, states} = tokenize(text)
  const at = (token, nth = 0) => {
    let from = -1
    for (let i = 0; i <= nth; i++) from = text.indexOf(token, from + 1)
    return ts.find(t => t.from <= from && t.to > from).type
  }
  assert.equal(at("say"), "string.quoted.triple")
  assert.equal(at('"hi"'), "string.quoted.triple")
  assert.equal(at("name"), "identifier")
  assert.equal(at("const", 1), "keyword")
  assert.equal(states[states.length - 1], "start")
})

test("keywords, types, functions", () => {
  assert.equal(typeOf("fn", "fn main"), "keyword")
  assert.equal(typeOf("return", "return self"), "keyword")
  assert.equal(typeOf("pub", "pub fn"), "keyword")
  assert.equal(typeOf("export", "export fn"), "keyword")
  assert.equal(typeOf("test", 'test "tokens'), "keyword")
  assert.equal(typeOf("main", "fn main"), "entity.name.function")
  assert.equal(typeOf("print", "print(token"), "support.function")
  assert.equal(typeOf("i64", "MAX_SIZE: i64"), "support.type")
  assert.equal(typeOf("Token", "struct Token"), "support.class")
  assert.equal(typeOf("MAX_SIZE", "const MAX_SIZE"), "constant.other")
  assert.equal(typeOf("None", "= None"), "constant.language")
  assert.equal(typeOf("true", "assert true"), "constant.language")
  assert.equal(typeOf("self", "self.type"), "variable.language")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(typeOf("type", "type: str"), "identifier")
  assert.equal(typeOf("type", "self.type"), "variable.other.member")
  assert.equal(typeOf("type", 'type: "name"'), "identifier")
  assert.equal(typeOf("type", "token.type"), "variable.other.member")
  assert.equal(typeOf("any", "fn any(self"), "entity.name.function")
  assert.equal(typeOf("any", "token.any("), "entity.name.function")
})

test("strings, interpolation, escapes", () => {
  assert.equal(typeOf("has area", '"{shape.name()} has area'), "string.quoted.double")
  assert.equal(typeOf("{", "{shape.name()}"), "paren.quasi.start")
  assert.equal(typeOf("shape", "{shape.name()}"), "identifier")
  assert.equal(typeOf("name", "{shape.name()}"), "entity.name.function")
  assert.equal(typeOf(":.2", "area():.2}"), "constant.other.placeholder")
  assert.equal(typeOf("\\n", '.2}\\n"'), "constant.language.escape")
  assert.equal(typeOf("if", '"{if grid.len'), "keyword")
  assert.equal(typeOf("full", '{ "full" }'), "string.quoted.double")
  assert.equal(typeOf("else", '} else { "empty"'), "keyword")
  assert.equal(typeOf("\\{", "\\{literal"), "constant.language.escape")
  assert.equal(typeOf("literal", "\\{literal"), "string.quoted.double")
  assert.equal(typeOf(":>8", "{MAX_SIZE:>8}"), "constant.other.placeholder")
  assert.equal(typeOf(":5", "{MASK:5}"), "constant.other.placeholder")
  assert.equal(typeOf(":<8.2", "{RATIO:<8.2}"), "constant.other.placeholder")
  assert.equal(typeOf("const", "const path"), "keyword")
  assert.equal(typeOf("/tmp/file", 'c"/tmp/file"'), "string.quoted.double")
  assert.equal(typeOf("'\\n'", "letter = '\\n'"), "string.quoted.single")
  assert.equal(typeOf("'\"'", "quote = '\"'"), "string.quoted.single")
  assert.equal(typeOf("const", "const double"), "keyword")
})

test("comments, numbers, attributes", () => {
  assert.equal(typeOf("// Tricky lines"), "comment.line.double-slash")
  assert.equal(typeOf("/// A documentation comment."), "comment.line.documentation")
  assert.equal(typeOf("1_000_000"), "constant.numeric")
  assert.equal(typeOf("0xFF_FF"), "constant.numeric")
  assert.equal(typeOf("3.14e-2"), "constant.numeric")
  assert.equal(typeOf("0", "0..10"), "constant.numeric")
  assert.equal(typeOf("10", "0..10"), "constant.numeric")
  assert.equal(typeOf("@inline"), "meta.annotation")
})

test("C interop: @export, extern struct, C function pointer types, C struct literals", () => {
  assert.equal(typeOf("@export", '@export("lib_scale")'), "meta.annotation")
  assert.equal(typeOf("lib_scale", '@export("lib_scale")'), "string.quoted.double")
  assert.equal(typeOf("extern", "extern struct Vec2"), "keyword")
  assert.equal(typeOf("Vec2", "extern struct Vec2"), "support.class")
  assert.equal(typeOf("extern", "cmp: extern fn"), "keyword")
  assert.equal(typeOf("fn", "cmp: extern fn"), "keyword")
  assert.equal(typeOf("i32", "*void): i32"), "support.type")
  assert.equal(typeOf("CGRect", "c.CGRect {"), "support.class")
})

test("children blocks, implicit members and constructors", () => {
  assert.equal(typeOf("Seconds", "fn Seconds"), "entity.name.function.constructor")
  assert.equal(typeOf("Window", 'Window("Clock")'), "entity.name.function.constructor")
  assert.equal(typeOf("Text", 'Text("Ticks"'), "entity.name.function.constructor")
  assert.equal(typeOf("Divider", "        Divider"), "constant.other.member")
  assert.equal(typeOf("Stopped", "== Stopped"), "constant.other.member")
  assert.equal(typeOf("Info", "[Info, Warning]"), "constant.other.member")
  assert.equal(typeOf("Warning", "[Info, Warning]"), "constant.other.member")
  assert.equal(typeOf("Seconds", "wait(Seconds"), "entity.name.function.constructor")
  assert.equal(typeOf("Millis", "plus(Millis"), "entity.name.function.constructor")
  assert.equal(typeOf("Clock", "n: i64): Clock"), "support.class")
  const {tokens: ts} = tokenize("fn f(): Status {\n    const a: Align = End\n    return Sent\n}\nconst s: [Shape] = []\n")
  const type = value => ts.find(t => t.value == value).type
  assert.equal(type("End"), "constant.other.member")
  assert.equal(type("Sent"), "constant.other.member")
  assert.equal(type("Align"), "support.class")
  assert.equal(type("Shape"), "support.class")
})

test("modes in fn types and closures, assignment bodies, method values, field calls, field attributes", () => {
  assert.equal(typeOf("@state", "@state ticks"), "meta.annotation")
  assert.equal(typeOf("mut", "fn(mut Clock, own"), "keyword")
  assert.equal(typeOf("own", "own String): bool"), "keyword")
  assert.equal(typeOf("mut", "(mut app) =>"), "keyword")
  assert.equal(typeOf("own", "own why"), "keyword")
  assert.equal(typeOf("reset", "Clock.reset"), "entity.name.function")
  assert.equal(typeOf("on_tick", "c.on_tick("), "entity.name.function")
})
