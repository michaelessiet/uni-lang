import {test} from "node:test"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRequire} from "node:module"
import {uniFiles} from "./files.mjs"

// CodeMirror 5's headless runMode, with the legacy mode loaded into it.
const CodeMirror = createRequire(import.meta.url)("codemirror5/addon/runmode/runmode.node.js")
const source = readFileSync(new URL("../legacy/uni-cm5.js", import.meta.url), "utf8")
new Function("CodeMirror", source)(CodeMirror)

const fixture = readFileSync(new URL("./fixture.uni", import.meta.url), "utf8")

function tokens(text) {
  const out = []
  let pos = 0
  CodeMirror.runMode(text, "text/x-uni", (token, style) => {
    out.push({from: pos, text: token, style: style || null})
    pos += token.length
  })
  return out
}

const fixtureTokens = tokens(fixture)

function styleOf(token, context = token) {
  const at = fixture.indexOf(context)
  assert.ok(at >= 0, `fixture has no ${JSON.stringify(context)}`)
  const from = at + context.indexOf(token)
  const found = fixtureTokens.find(t => t.from <= from && t.from + t.text.length >= from + token.length)
  return found ? found.style : null
}

test("the mode and MIME type are registered", () => {
  assert.equal(CodeMirror.resolveMode("text/x-uni").name, "uni")
})

test("every real .uni file tokenizes, and the text is kept", () => {
  const files = uniFiles()
  for (const file of files) {
    assert.equal(tokens(file.text).map(t => t.text).join(""), file.text, file.name)
  }
  console.log(`tokenized ${files.length} files`)
})

test("fixture tokens", () => {
  assert.equal(styleOf("fn", "fn main"), "keyword")
  assert.equal(styleOf("return", "return self"), "keyword")
  assert.equal(styleOf("export", "export fn"), "keyword")
  assert.equal(styleOf("main", "fn main"), "def")
  assert.equal(styleOf("i64", "MAX_SIZE: i64"), "type")
  assert.equal(styleOf("Token", "struct Token"), "type")
  assert.equal(styleOf("MAX_SIZE", "const MAX_SIZE"), "variable-2")
  assert.equal(styleOf("// Tricky lines"), "comment")
  assert.equal(styleOf("1_000_000"), "number")
  assert.equal(styleOf("0xFF_FF"), "number")
  assert.equal(styleOf("3.14e-2"), "number")
  assert.equal(styleOf("0", "0..10"), "number")
  assert.equal(styleOf("10", "0..10"), "number")
  assert.equal(styleOf("@inline"), "meta")
  assert.equal(styleOf("None", "= None"), "atom")
  assert.equal(styleOf("'\\n'", "letter = '\\n'"), "string")
  assert.equal(styleOf('c"/tmp/file"'.slice(0, 2), 'c"/tmp/file"'), "string")
})

test("C interop: @export, extern struct, C function pointer types, C struct literals", () => {
  assert.equal(styleOf("@export", '@export("lib_scale")'), "meta")
  assert.equal(styleOf("extern", "extern struct Vec2"), "keyword")
  assert.equal(styleOf("Vec2", "extern struct Vec2"), "type")
  assert.equal(styleOf("extern", "cmp: extern fn"), "keyword")
  assert.equal(styleOf("fn", "cmp: extern fn"), "keyword")
  assert.equal(styleOf("i32", "*void): i32"), "type")
  assert.equal(styleOf("CGRect", "c.CGRect {"), "type")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(styleOf("type", "type: str"), "property")
  assert.equal(styleOf("type", "self.type"), "property")
  assert.equal(styleOf("type", 'type: "name"'), "property")
  assert.equal(styleOf("any", "fn any(self"), "def")
  assert.equal(styleOf("any", "token.any("), "property")
})

test("strings and interpolation", () => {
  assert.equal(styleOf("has area", '"{shape.name()} has area'), "string")
  assert.equal(styleOf("{", "{shape.name()}"), "bracket")
  assert.equal(styleOf("shape", "{shape.name()}"), "variable")
  assert.equal(styleOf(":.2", "area():.2}"), "string-2")
  assert.equal(styleOf("\\n", '.2}\\n"'), "string-2")
  assert.equal(styleOf("if", '"{if grid.len'), "keyword")
  assert.equal(styleOf("full", '{ "full" }'), "string")
  assert.equal(styleOf("else", '} else { "empty"'), "keyword")
  assert.equal(styleOf("\\{", "\\{literal"), "string-2")
  assert.equal(styleOf("literal", "\\{literal"), "string")
  assert.equal(styleOf(":>8", "{MAX_SIZE:>8}"), "string-2")
  assert.equal(styleOf(":5", "{MASK:5}"), "string-2")
  assert.equal(styleOf(":x", "{MASK:x}"), "string-2")
  assert.equal(styleOf(":<8.2", "{RATIO:<8.2}"), "string-2")
  assert.equal(styleOf("const", "const path"), "keyword")
})

test("a multi-line string runs to its closing quotes", () => {
  const ts = tokens('const s = """\n    say "hi" to {name}\n    """\nconst after = 1\n')
  const style = text => ts.find(t => t.text.includes(text)).style
  assert.equal(style("say"), "string")
  assert.equal(style("hi"), "string")
  assert.equal(style("name"), "variable")
  assert.deepEqual(ts.filter(t => t.text == "const").map(t => t.style), ["keyword", "keyword"])
})

test("`select` is a keyword only before `{`", () => {
  const ts = tokens("select {\n    await quit.receive() => return\n}\nconst select = 1\n")
  assert.deepEqual(ts.filter(t => t.text == "select").map(t => t.style), ["keyword", "variable"])
})

test("indentation follows the braces", () => {
  const mode = CodeMirror.getMode({indentUnit: 4}, "uni")
  const state = CodeMirror.startState(mode)
  const lines = ["fn main() {", "    if a {", "        b(", "            c)", "    }", "}"]
  const got = []
  for (const line of lines) {
    got.push(mode.indent(state, line.trim()))
    const stream = new CodeMirror.StringStream(line)
    while (!stream.eol()) {
      mode.token(stream, state)
      stream.start = stream.pos
    }
  }
  assert.deepEqual(got, [0, 4, 8, 12, 4, 0])
})

test("implicit members, constructors, modes and field attributes", () => {
  const ts = tokens("struct D {\n    @state n: i64\n    fn Seconds(n: i64): D { return D { n: n } }\n}\nfn f(s: Status): bool {\n    const g = (mut s) => s.n += 1\n    if s == Sending { return Sent }\n    return Seconds(1).n == 0\n}\n")
  const style = (text, nth = 0) => ts.filter(t => t.text == text)[nth].style
  assert.equal(style("@state"), "meta")
  assert.equal(style("Seconds"), "def")
  assert.equal(style("Sending"), "atom")
  assert.equal(style("Sent"), "atom")
  assert.equal(style("Seconds", 1), "type")
  assert.equal(style("mut"), "keyword")
})
