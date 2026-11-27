import {test} from "node:test"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {tagHighlighter, tags as t, highlightTree} from "@lezer/highlight"
import {parser, uniHighlighting} from "../dist/index.js"
import {uniFiles} from "./files.mjs"

const fixture = readFileSync(new URL("./fixture.uni", import.meta.url), "utf8")

function errorNodes(text) {
  const errors = []
  parser.parse(text).iterate({enter(node) { if (node.type.isError) errors.push(node.from) }})
  return errors
}

test("every real .uni file parses with no error nodes", () => {
  const files = uniFiles()
  assert.ok(files.length >= 90, `found only ${files.length} files`)
  const failures = []
  for (const file of files) {
    const errors = errorNodes(file.text)
    if (errors.length) {
      const line = file.text.slice(0, errors[0]).split("\n").length
      failures.push(`${file.name}:${line} (${errors.length} error nodes)`)
    }
  }
  console.log(`parsed ${files.length - failures.length}/${files.length} files with no error nodes`)
  assert.deepEqual(failures, [])
})

test("the fixture parses with no error nodes", () => {
  assert.deepEqual(errorNodes(fixture), [])
})

// Classes for the tags the tests look at; a more specific tag comes first.
const classes = tagHighlighter([
  {tag: t.function(t.definition(t.variableName)), class: "function-definition"},
  {tag: t.function(t.variableName), class: "function-call"},
  {tag: t.function(t.propertyName), class: "method-call"},
  {tag: [t.constant(t.variableName), t.definition(t.constant(t.variableName))], class: "constant"},
  {tag: t.definition(t.variableName), class: "variable-definition"},
  {tag: t.definition(t.typeName), class: "type-definition"},
  {tag: t.definition(t.propertyName), class: "field-definition"},
  {tag: t.variableName, class: "variable"},
  {tag: t.propertyName, class: "property"},
  {tag: t.labelName, class: "label"},
  {tag: t.typeName, class: "type"},
  {tag: t.namespace, class: "namespace"},
  {tag: t.controlKeyword, class: "keyword control"},
  {tag: t.definitionKeyword, class: "keyword definition"},
  {tag: t.moduleKeyword, class: "keyword module"},
  {tag: t.modifier, class: "keyword modifier"},
  {tag: t.operatorKeyword, class: "keyword operator"},
  {tag: t.self, class: "self"},
  {tag: t.null, class: "null"},
  {tag: t.atom, class: "atom"},
  {tag: t.bool, class: "bool"},
  {tag: t.special(t.string), class: "format-spec"},
  {tag: t.string, class: "string"},
  {tag: t.character, class: "character"},
  {tag: t.escape, class: "escape"},
  {tag: t.special(t.brace), class: "interpolation-brace"},
  {tag: t.docComment, class: "doc-comment"},
  {tag: t.lineComment, class: "comment"},
  {tag: t.integer, class: "integer"},
  {tag: t.float, class: "float"},
  {tag: t.annotation, class: "attribute"},
  {tag: t.operator, class: "operator"}
])

function highlight(text) {
  const tree = parser.configure({props: [uniHighlighting]}).parse(text)
  const spans = []
  highlightTree(tree, classes, (from, to, cls) => spans.push({from, to, cls, text: text.slice(from, to)}))
  return spans
}

const spans = highlight(fixture)

// The class of `token` where it appears as `token` inside `context`.
function classOf(token, context = token) {
  const at = fixture.indexOf(context)
  assert.ok(at >= 0, `fixture has no ${JSON.stringify(context)}`)
  const from = at + context.indexOf(token)
  const span = spans.find(s => s.from <= from && s.to >= from + token.length)
  return span ? span.cls : null
}

test("keywords", () => {
  assert.equal(classOf("fn", "fn main"), "keyword definition")
  assert.equal(classOf("struct", "struct Token"), "keyword definition")
  assert.equal(classOf("return", "return self.type"), "keyword control")
  assert.equal(classOf("if", "if i % 2"), "keyword control")
  assert.equal(classOf("pub", "pub fn"), "keyword modifier")
  assert.equal(classOf("export", "export fn"), "keyword modifier")
  assert.equal(classOf("mut", "mut out"), "keyword modifier")
  assert.equal(classOf("import", "import util"), "keyword module")
  assert.equal(classOf("link", 'link "m"'), "keyword module")
  assert.equal(classOf("test", 'test "tokens'), "keyword definition")
  assert.equal(classOf("assert", "assert true"), "keyword operator")
})

test("a keyword after a dot or before a colon is a name", () => {
  assert.equal(classOf("type", "type: str"), "field-definition")
  assert.equal(classOf("type", "self.type"), "property")
  assert.equal(classOf("type", 'type: "name"'), "property")
  assert.equal(classOf("type", "token.type"), "property")
  assert.equal(classOf("any", "fn any(self"), "function-definition")
  assert.equal(classOf("any", "token.any("), "method-call")
})

test("types", () => {
  assert.equal(classOf("i64", "MAX_SIZE: i64"), "type")
  assert.equal(classOf("Token", "struct Token"), "type-definition")
  assert.equal(classOf("Show", "implements Show"), "type")
  assert.equal(classOf("String", "): String"), "type")
  assert.equal(classOf("List", "List<List<i64>>.new"), "type")
  assert.equal(classOf("i64", "i64>>.new"), "type")
  assert.equal(classOf("Token", "Token { type"), "type")
  assert.equal(classOf("Shape", "T: Shape"), "type")
})

test("functions", () => {
  assert.equal(classOf("describe", "fn describe"), "function-definition")
  assert.equal(classOf("main", "fn main"), "function-definition")
  assert.equal(classOf("print", "print(token"), "function-call")
  assert.equal(classOf("double", "double(i)"), "function-call")
  assert.equal(classOf("push", "grid.push"), "method-call")
  assert.equal(classOf("new", ">>.new()"), "method-call")
})

test("strings, interpolation and escapes", () => {
  assert.equal(classOf("has area", '"{shape.name()} has area'), "string")
  assert.equal(classOf("{", "{shape.name()}"), "interpolation-brace")
  assert.equal(classOf("}", "{shape.name()}".slice(-1) + " has"), "interpolation-brace")
  assert.equal(classOf("shape", "{shape.name()}"), "variable")
  assert.equal(classOf("name", "{shape.name()}"), "method-call")
  assert.equal(classOf(":.2", "area():.2}"), "format-spec")
  assert.equal(classOf("\\n", '.2}\\n"'), "escape")
  // Nested braces and strings inside an interpolation do not end the string.
  assert.equal(classOf("if", '"{if grid.len'), "keyword control")
  assert.equal(classOf("full", '{ "full" }'), "string")
  assert.equal(classOf("else", '} else { "empty"'), "keyword control")
  assert.equal(classOf("\\{", "\\{literal"), "escape")
  assert.equal(classOf("literal", "\\{literal"), "string")
  assert.equal(classOf("MAX_SIZE", "{MAX_SIZE:>8}"), "constant")
  assert.equal(classOf(":>8", "{MAX_SIZE:>8}"), "format-spec")
  assert.equal(classOf(":5", "{MASK:5}"), "format-spec")
  assert.equal(classOf(":x", "{MASK:x}"), "format-spec")
  assert.equal(classOf(":<8.2", "{RATIO:<8.2}"), "format-spec")
  assert.equal(classOf("/tmp/file", 'c"/tmp/file"'), "string")
  assert.equal(classOf("'\\n'", "letter = '\\n'"), "character")
  assert.equal(classOf("label", "const label"), "variable-definition")
})

test("multi-line strings and match guards", () => {
  const text = 'fn main() {\n    const s = """\n        say "hi" to {name}\n        """\n    match n {\n        Some(x) if x > 1 => print(s)\n        _ => {}\n    }\n}\n'
  assert.deepEqual(errorNodes(text), [])
  const strings = []
  parser.parse(text).iterate({enter(node) { if (node.name == "String") strings.push(text.slice(node.from, node.to)) }})
  assert.equal(strings[0], '"""\n        say "hi" to {name}\n        """')
})

test("comments, numbers, attributes, constants", () => {
  assert.equal(classOf("// Tricky lines"), "comment")
  assert.equal(classOf("/// A documentation comment."), "doc-comment")
  assert.equal(classOf("1_000_000"), "integer")
  assert.equal(classOf("0xFF_FF"), "integer")
  assert.equal(classOf("0b1010"), "integer")
  assert.equal(classOf("3.14e-2"), "float")
  assert.equal(classOf("0", "0..10"), "integer")
  assert.equal(classOf("10", "0..10"), "integer")
  assert.equal(classOf("@", "@inline"), "attribute")
  assert.equal(classOf("inline", "@inline"), "attribute")
  assert.equal(classOf("MAX_SIZE", "const MAX_SIZE"), "constant")
  assert.equal(classOf("None", "= None"), "atom")
  assert.equal(classOf("null", "= null"), "null")
  assert.equal(classOf("true", "assert true"), "bool")
  assert.equal(classOf("self", "self.type"), "self")
  assert.equal(classOf("util", "import util"), "namespace")
})

test("statements end at a newline unless the next line continues them", () => {
  const tree = parser.parse("fn f() {\n    const a = b\n        .c()\n        ?? d\n    e()\n}\n")
  const names = []
  tree.iterate({enter(node) { if (/Declaration$|Statement$/.test(node.name)) names.push(node.name) }})
  assert.deepEqual(names, ["FunctionDeclaration", "VariableDeclaration", "ExpressionStatement"])
})

test("a `{` in the header of if/while/for/match opens the body", () => {
  const text = "fn f() {\n    if light == Red { stop() }\n    for p in Points { go(p) }\n    const q = Point { x: 1 }\n    repeat(3) { go(q) }\n}\n"
  assert.deepEqual(errorNodes(text), [])
  const names = []
  parser.parse(text).iterate({enter(node) { if (node.name == "StructLiteral" || node.name == "Block") names.push(node.name) }})
  assert.deepEqual(names, ["Block", "Block", "Block", "StructLiteral", "Block"])
})
