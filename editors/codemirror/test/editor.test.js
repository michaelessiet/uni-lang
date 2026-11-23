import {test} from "node:test"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRequire} from "node:module"
import {EditorState} from "@codemirror/state"
import {
  syntaxTree, ensureSyntaxTree, getIndentation, indentUnit, foldable, matchBrackets, LanguageSupport
} from "@codemirror/language"
import {CompletionContext} from "@codemirror/autocomplete"
import {uni, uniLanguage, uniKeywordCompletion, uniLocalCompletion} from "../dist/index.js"

const fixture = readFileSync(new URL("./fixture.uni", import.meta.url), "utf8")

function stateOf(doc) {
  return EditorState.create({doc, extensions: [uni(), indentUnit.of("    ")]})
}

test("uni() is a LanguageSupport and the editor state has a syntax tree", () => {
  assert.ok(uni() instanceof LanguageSupport)
  const state = stateOf(fixture)
  const tree = ensureSyntaxTree(state, state.doc.length, 5000)
  assert.equal(tree.type.name, "Program")
  assert.equal(tree.length, state.doc.length)
  assert.equal(syntaxTree(state).topNode.getChild("FunctionDeclaration").name, "FunctionDeclaration")
  let errors = 0
  tree.iterate({enter(node) { if (node.type.isError) errors++ }})
  assert.equal(errors, 0)
})

test("the CommonJS build loads", () => {
  const cjs = createRequire(import.meta.url)("../dist/index.cjs")
  assert.equal(typeof cjs.uni, "function")
  assert.equal(cjs.uniLanguage.name, "uni")
})

test("language data: comments and brackets", () => {
  const state = stateOf("fn main() {}")
  assert.deepEqual(state.languageDataAt("commentTokens", 3), [{line: "//"}])
  assert.ok(state.languageDataAt("closeBrackets", 3)[0].brackets.includes("{"))
  assert.equal(uniLanguage.name, "uni")
})

test("indentation", () => {
  const doc = `struct Point {
    x: i64
}
fn main() {
    const total = grid
        .map((row) => row.len)
    for i in 0..3 {
        print(
            i,
        )
        match i {
            0 => zero(),
        }
        const p = Point {
            x: i,
        }
    }
}`
  const state = stateOf(doc)
  ensureSyntaxTree(state, state.doc.length, 5000)
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n)
    assert.equal(getIndentation(state, line.from), /^ */.exec(line.text)[0].length, `line ${n}: ${line.text}`)
  }
})

test("indentation after an open brace at the end of the document", () => {
  const state = stateOf("fn main() {\n")
  assert.equal(getIndentation(state, state.doc.length), 4)
})

test("folding and bracket matching", () => {
  const doc = "fn main() {\n    go()\n}\n"
  const state = stateOf(doc)
  ensureSyntaxTree(state, state.doc.length, 5000)
  const line = state.doc.line(1)
  assert.deepEqual(foldable(state, line.from, line.to), {from: doc.indexOf("{") + 1, to: doc.indexOf("}")})
  const match = matchBrackets(state, doc.indexOf("{"), 1)
  assert.ok(match && match.matched)
  assert.equal(match.end.from, doc.indexOf("}"))
  // The braces of an interpolation match each other, not the block's.
  const text = 'fn f() { print("a {b} c") }'
  const inner = matchBrackets(stateOf(text), text.indexOf("{b"), 1)
  assert.ok(inner && inner.matched)
  assert.equal(inner.end.from, text.indexOf("} c"))
})

test("completion: keywords, snippets and local names", async () => {
  const doc = "fn compute_total() {}\nstruct Point {}\nfn main() {\n    comp\n}\n"
  const state = stateOf(doc)
  ensureSyntaxTree(state, state.doc.length, 5000)
  const pos = doc.indexOf("comp\n") + 4
  const local = await uniLocalCompletion(new CompletionContext(state, pos, true))
  const labels = local.options.map(o => o.label)
  assert.ok(labels.includes("compute_total"))
  assert.ok(labels.includes("Point"))
  assert.equal(local.from, pos - 4)
  const keywords = await uniKeywordCompletion(new CompletionContext(state, pos, true))
  assert.ok(keywords.options.some(o => o.label == "continue"))
  assert.ok(keywords.options.some(o => o.label == "match" && o.detail))
  // Nothing inside a string or a comment.
  const inString = stateOf('const a = "comp"')
  assert.equal(await uniKeywordCompletion(new CompletionContext(inString, 14, true)), null)
})
