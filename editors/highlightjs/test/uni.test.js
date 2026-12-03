import {test} from "node:test"
import assert from "node:assert/strict"
import {createRequire} from "node:module"
import hljs from "highlight.js/lib/common"
import uni from "../uni.js"
import {uniFiles, fixture, htmlSpans, offsetOf} from "../../codemirror/test/files.mjs"

hljs.registerLanguage("uni", uni)

const spans = htmlSpans(hljs.highlight(fixture, {language: "uni"}).value)

// The innermost class of `token` where it appears inside `context`.
function scopeOf(token, context) {
  const from = offsetOf(fixture, token, context)
  const span = spans.find(s => s.from <= from && s.to >= from + token.length)
  assert.ok(span, `${JSON.stringify(token)} is split over several spans`)
  return span.classes.length ? span.classes.filter(c => c.startsWith("hljs-")).pop() : null
}

function outerScopes(token, context) {
  const from = offsetOf(fixture, token, context)
  return spans.find(s => s.from <= from && s.to > from).classes
}

test("every real .uni file highlights without an illegal match, text kept", () => {
  const files = uniFiles()
  for (const file of files) {
    const result = hljs.highlight(file.text, {language: "uni"})
    assert.equal(result.illegal, false, file.name)
    assert.equal(htmlSpans(result.value).map(s => s.text).join(""), file.text, file.name)
  }
  console.log(`highlighted ${files.length} files`)
})

test("keywords, types, functions", () => {
  assert.equal(scopeOf("fn", "fn main"), "hljs-keyword")
  assert.equal(scopeOf("return", "return self"), "hljs-keyword")
  assert.equal(scopeOf("export", "export fn"), "hljs-keyword")
  assert.equal(scopeOf("test", 'test "tokens'), "hljs-keyword")
  assert.equal(scopeOf("main", "fn main"), "hljs-title")
  assert.equal(scopeOf("describe", "fn describe"), "hljs-title")
  assert.equal(scopeOf("print", "print(token"), "hljs-title")
  assert.equal(scopeOf("i64", "MAX_SIZE: i64"), "hljs-type")
  assert.equal(scopeOf("String", "): String"), "hljs-type")
  assert.equal(scopeOf("Token", "struct Token"), "hljs-title")
  assert.equal(scopeOf("Shape", "T: Shape"), "hljs-title")
  assert.equal(scopeOf("MAX_SIZE", "const MAX_SIZE"), "hljs-variable")
  assert.equal(scopeOf("None", "= None"), "hljs-literal")
  assert.equal(scopeOf("true", "assert true"), "hljs-literal")
  assert.equal(scopeOf("self", "self.type"), "hljs-built_in")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(scopeOf("type", "type: str"), null)
  assert.equal(scopeOf("type", "self.type"), "hljs-property")
  assert.equal(scopeOf("type", 'type: "name"'), null)
  assert.equal(scopeOf("type", "token.type"), "hljs-property")
  assert.equal(scopeOf("any", "fn any(self"), "hljs-title")
  assert.equal(scopeOf("any", "token.any("), "hljs-title")
})

test("strings, interpolation, escapes", () => {
  assert.equal(scopeOf("has area", '"{shape.name()} has area'), "hljs-string")
  assert.deepEqual(outerScopes("shape", "{shape.name()}"), ["hljs-string", "hljs-subst"])
  assert.equal(scopeOf("name", "{shape.name()}"), "hljs-title")
  assert.equal(scopeOf(":.2", "area():.2}"), "hljs-meta")
  assert.equal(scopeOf("\\n", '.2}\\n"'), "hljs-char")
  assert.equal(scopeOf("if", '"{if grid.len'), "hljs-keyword")
  assert.equal(scopeOf("full", '{ "full" }'), "hljs-string")
  assert.equal(scopeOf("else", '} else { "empty"'), "hljs-keyword")
  assert.equal(scopeOf("\\{", "\\{literal"), "hljs-char")
  assert.equal(scopeOf("literal", "\\{literal"), "hljs-string")
  assert.equal(scopeOf(":>8", "{MAX_SIZE:>8}"), "hljs-meta")
  assert.equal(scopeOf(":5", "{MASK:5}"), "hljs-meta")
  assert.equal(scopeOf(":<8.2", "{RATIO:<8.2}"), "hljs-meta")
  // The string ends where it should: the next line is code again.
  assert.equal(scopeOf("const", "const path"), "hljs-keyword")
  assert.equal(scopeOf("/tmp/file", 'c"/tmp/file"'), "hljs-string")
  assert.equal(scopeOf("'\\n'", "letter = '\\n'"), "hljs-string")
  assert.equal(scopeOf("'\"'", "quote = '\"'"), "hljs-string")
  assert.equal(scopeOf("const", "const double"), "hljs-keyword")
})

test("comments, numbers, attributes", () => {
  assert.equal(scopeOf("// Tricky lines", "// Tricky lines"), "hljs-comment")
  assert.equal(scopeOf("1_000_000"), "hljs-number")
  assert.equal(scopeOf("0xFF_FF"), "hljs-number")
  assert.equal(scopeOf("0b1010"), "hljs-number")
  assert.equal(scopeOf("3.14e-2"), "hljs-number")
  assert.equal(scopeOf("0", "0..10"), "hljs-number")
  assert.equal(scopeOf("10", "0..10"), "hljs-number")
  assert.equal(scopeOf("@inline"), "hljs-meta")
})

test("select, if const, ?? return, own self, attributes with arguments", () => {
  const text = [
    "@deprecated(\"use `close`\", replace: \"close\")",
    "fn stop(own self) {",
    "    if const x = next() { go(x) }",
    "    const v = opt ?? return",
    "    select {",
    "        await quit.receive() => return",
    "    }",
    "    const select = 1",
    "}"
  ].join("\n")
  const result = htmlSpans(hljs.highlight(text, {language: "uni"}).value)
  const scope = (token, context = token) => {
    const from = offsetOf(text, token, context)
    const span = result.find(s => s.from <= from && s.to >= from + token.length)
    return span.classes.filter(c => c.startsWith("hljs-")).pop() || null
  }
  assert.equal(scope("@deprecated"), "hljs-meta")
  assert.equal(scope("own", "(own self"), "hljs-keyword")
  assert.equal(scope("self", "(own self"), "hljs-built_in")
  assert.equal(scope("const", "if const"), "hljs-keyword")
  assert.equal(scope("return", "?? return"), "hljs-keyword")
  assert.equal(scope("select", "select {"), "hljs-keyword")
  assert.equal(scope("select", "select = 1"), null)
})

test("C interop: @export, extern struct, C function pointer types, C struct literals", () => {
  assert.equal(scopeOf("@export", '@export("lib_scale")'), "hljs-meta")
  assert.equal(scopeOf("extern", "extern struct Vec2"), "hljs-keyword")
  assert.equal(scopeOf("Vec2", "extern struct Vec2"), "hljs-title")
  assert.equal(scopeOf("extern", "cmp: extern fn"), "hljs-keyword")
  assert.equal(scopeOf("fn", "cmp: extern fn"), "hljs-keyword")
  assert.equal(scopeOf("i32", "*void): i32"), "hljs-type")
  assert.equal(scopeOf("CGRect", "c.CGRect {"), "hljs-title")
})

test("children blocks, implicit members and constructors", () => {
  assert.equal(scopeOf("Seconds", "fn Seconds"), "hljs-title")
  assert.equal(scopeOf("Window", 'Window("Clock")'), "hljs-title")
  assert.ok(outerScopes("Window", 'Window("Clock")').includes("invoke__"))
  assert.equal(scopeOf("Divider", "        Divider"), "hljs-symbol")
  assert.equal(scopeOf("Stopped", "== Stopped"), "hljs-symbol")
  assert.equal(scopeOf("Info", "[Info, Warning]"), "hljs-symbol")
  assert.equal(scopeOf("Warning", "[Info, Warning]"), "hljs-symbol")
  assert.ok(outerScopes("Millis", "plus(Millis").includes("invoke__"))
  assert.equal(scopeOf("plus", ".plus(Millis"), "hljs-title")
  const html = hljs.highlight("fn f(): Status {\n    const a: Align = End\n    return Sent\n}\nconst s: [Shape] = []\n", {language: "uni"}).value
  const ss = htmlSpans(html)
  const cls = text => ss.find(s => s.text == text).classes.filter(c => c.startsWith("hljs-")).pop()
  assert.equal(cls("End"), "hljs-symbol")
  assert.equal(cls("Sent"), "hljs-symbol")
  assert.equal(cls("Align"), "hljs-title")
  assert.equal(cls("Shape"), "hljs-title")
})

test("modes in fn types and closures, assignment bodies, method values, field calls, field attributes", () => {
  assert.equal(scopeOf("@state", "@state ticks"), "hljs-meta")
  assert.equal(scopeOf("mut", "fn(mut Clock, own"), "hljs-keyword")
  assert.equal(scopeOf("own", "own String): bool"), "hljs-keyword")
  assert.equal(scopeOf("mut", "(mut app) =>"), "hljs-keyword")
  assert.equal(scopeOf("own", "own why"), "hljs-keyword")
  assert.equal(scopeOf("reset", "Clock.reset"), "hljs-title")
  assert.ok(outerScopes("reset", "Clock.reset").includes("function_"))
  assert.equal(scopeOf("on_tick", "c.on_tick("), "hljs-title")
})

test("the CommonJS build registers too", () => {
  const cjs = createRequire(import.meta.url)("../dist/uni.cjs")
  const other = hljs.newInstance()
  other.registerLanguage("uni", cjs)
  assert.match(other.highlight("fn main() {}", {language: "uni"}).value, /hljs-keyword/)
})

test("auto-detection picks Uni for Uni code", () => {
  // Among highlight.js's common languages (lib/common). Against all 190
  // languages detection is unreliable: short files score higher as DNS zone files.
  assert.equal(hljs.highlightAuto(fixture).language, "uni")
  const files = uniFiles().filter(f => f.text.length > 400)
  const detected = files.filter(f => hljs.highlightAuto(f.text).language == "uni")
  console.log(`auto-detected ${detected.length}/${files.length} files as Uni`)
  assert.ok(detected.length >= files.length * 0.7, `only ${detected.length}/${files.length} files detected`)
})
