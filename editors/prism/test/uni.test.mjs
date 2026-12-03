import {test} from "node:test"
import assert from "node:assert/strict"
import {createRequire} from "node:module"
import {uniFiles, fixture, offsetOf} from "../../codemirror/test/files.mjs"

const require = createRequire(import.meta.url)
const Prism = require("prismjs")
globalThis.Prism = Prism
require("../prism-uni.js")

// Every piece of text with the types of the tokens around it, outermost first.
function flatten(tokens, types = [], out = [], pos = {at: 0}) {
  for (const token of [].concat(tokens)) {
    if (typeof token == "string") {
      out.push({from: pos.at, to: pos.at + token.length, text: token, types})
      pos.at += token.length
    } else {
      flatten(token.content, types.concat(token.type), out, pos)
    }
  }
  return out
}

const tokenize = text => flatten(Prism.tokenize(text, Prism.languages.uni))
const pieces = tokenize(fixture)

// The types around `token` where it appears inside `context`, without the
// wrappers of an interpolation.
function typesOf(token, context) {
  const from = offsetOf(fixture, token, context)
  const piece = pieces.find(p => p.from <= from && p.to >= from + token.length)
  assert.ok(piece, `${JSON.stringify(token)} is split over several tokens`)
  return piece.types.filter(t => t != "interpolation" && t != "expression").join(" ")
}

test("every real .uni file tokenizes, text kept", () => {
  const files = uniFiles()
  for (const file of files) {
    assert.equal(tokenize(file.text).map(p => p.text).join(""), file.text, file.name)
    assert.ok(Prism.highlight(file.text, Prism.languages.uni, "uni").length >= file.text.length)
  }
  console.log(`tokenized ${files.length} files`)
})

test("keywords, types, functions", () => {
  assert.equal(typesOf("fn", "fn main"), "keyword")
  assert.equal(typesOf("return", "return self"), "keyword")
  assert.equal(typesOf("export", "export fn"), "keyword")
  assert.equal(typesOf("test", 'test "tokens'), "keyword")
  assert.equal(typesOf("main", "fn main"), "function-definition")
  assert.equal(typesOf("print", "print(token"), "function")
  assert.equal(typesOf("i64", "MAX_SIZE: i64"), "builtin")
  assert.equal(typesOf("Token", "struct Token"), "class-name")
  assert.equal(typesOf("Shape", "T: Shape"), "type-name")
  assert.equal(typesOf("MAX_SIZE", "const MAX_SIZE"), "constant")
  assert.equal(typesOf("None", "= None"), "constant")
  assert.equal(typesOf("true", "assert true"), "boolean")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(typesOf("type", "type: str"), "field-name")
  assert.equal(typesOf("type", "self.type"), "property")
  assert.equal(typesOf("type", 'type: "name"'), "field-name")
  assert.equal(typesOf("type", "token.type"), "property")
  assert.equal(typesOf("any", "fn any(self"), "function-definition")
  assert.equal(typesOf("any", "token.any("), "method")
})

test("strings, interpolation, escapes", () => {
  assert.equal(typesOf("has area", '"{shape.name()} has area'), "string")
  assert.equal(typesOf("{", "{shape.name()}"), "string interpolation-punctuation")
  assert.equal(typesOf("shape", "{shape.name()}"), "string")
  assert.equal(typesOf("name", "{shape.name()}"), "string method")
  assert.equal(typesOf(":.2", "area():.2}"), "string format-spec")
  assert.equal(typesOf("\\n", '.2}\\n"'), "string escape")
  assert.equal(typesOf("if", '"{if grid.len'), "string keyword")
  assert.equal(typesOf("full", '{ "full" }'), "string string")
  assert.equal(typesOf("else", '} else { "empty"'), "string keyword")
  assert.equal(typesOf("\\{", "\\{literal"), "string escape")
  assert.equal(typesOf("literal", "\\{literal"), "string")
  assert.equal(typesOf(":>8", "{MAX_SIZE:>8}"), "string format-spec")
  assert.equal(typesOf(":5", "{MASK:5}"), "string format-spec")
  assert.equal(typesOf(":<8.2", "{RATIO:<8.2}"), "string format-spec")
  assert.equal(typesOf("const", "const path"), "keyword")
  assert.equal(typesOf("/tmp/file", 'c"/tmp/file"'), "c-string")
  assert.equal(typesOf("'\\n'", "letter = '\\n'"), "char")
  assert.equal(typesOf("'\"'", "quote = '\"'"), "char")
  assert.equal(typesOf("const", "const double"), "keyword")
})

test("comments, numbers, attributes", () => {
  assert.equal(typesOf("// Tricky lines"), "comment")
  assert.equal(typesOf("1_000_000"), "number")
  assert.equal(typesOf("0xFF_FF"), "number")
  assert.equal(typesOf("0b1010"), "number")
  assert.equal(typesOf("3.14e-2"), "number")
  assert.equal(typesOf("0", "0..10"), "number")
  assert.equal(typesOf("10", "0..10"), "number")
  assert.equal(typesOf("@inline"), "attribute")
})

test("C interop: @export, extern struct, C function pointer types, C struct literals", () => {
  assert.equal(typesOf("@export", '@export("lib_scale")'), "attribute")
  assert.equal(typesOf("lib_scale", '@export("lib_scale")'), "string")
  assert.equal(typesOf("extern", "extern struct Vec2"), "keyword")
  assert.equal(typesOf("Vec2", "extern struct Vec2"), "class-name")
  assert.equal(typesOf("extern", "cmp: extern fn"), "keyword")
  assert.equal(typesOf("fn", "cmp: extern fn"), "keyword")
  assert.equal(typesOf("i32", "*void): i32"), "builtin")
  assert.equal(typesOf("CGRect", "c.CGRect {"), "type-name")
})

test("children blocks, implicit members and constructors", () => {
  assert.equal(typesOf("Seconds", "fn Seconds"), "function-definition")
  assert.equal(typesOf("Window", 'Window("Clock")'), "constructor")
  assert.equal(typesOf("Text", 'Text("Ticks"'), "constructor")
  assert.equal(typesOf("Divider", "        Divider"), "implicit-member")
  assert.equal(typesOf("Stopped", "== Stopped"), "implicit-member")
  assert.equal(typesOf("Info", "[Info, Warning]"), "member-list implicit-member")
  assert.equal(typesOf("Warning", "[Info, Warning]"), "member-list implicit-member")
  assert.equal(typesOf("Millis", "plus(Millis"), "constructor")
  assert.equal(typesOf("plus", ".plus(Millis"), "method")
  const ps = tokenize("fn f(): Status {\n    const a: Align = End\n    const p = Point { x: 1 }\n    return Sent\n}\nconst s: [Shape] = []\n")
  const types = text => ps.find(p => p.text == text).types.join(" ")
  assert.equal(types("End"), "implicit-member")
  assert.equal(types("Sent"), "implicit-member")
  assert.equal(types("Align"), "type-name")
  assert.equal(types("Point"), "type-name")
  assert.equal(types("Shape"), "type-name")
})

test("modes in fn types and closures, assignment bodies, method values, field calls, field attributes", () => {
  assert.equal(typesOf("@state", "@state ticks"), "attribute")
  assert.equal(typesOf("mut", "fn(mut Clock, own"), "keyword")
  assert.equal(typesOf("own", "own String): bool"), "keyword")
  assert.equal(typesOf("mut", "(mut app) =>"), "keyword")
  assert.equal(typesOf("own", "own why"), "keyword")
  assert.equal(typesOf("+=", "ticks += 1"), "operator")
  assert.equal(typesOf("reset", "Clock.reset"), "method-value")
  assert.equal(typesOf("on_tick", "c.on_tick("), "method")
})
