import {syntaxTree} from "@codemirror/language"
import {snippetCompletion, ifNotIn, completeFromList} from "@codemirror/autocomplete"

const keywords = [
  "any", "as", "assert", "async", "await", "break", "const", "continue", "defer", "else",
  "enum", "export", "extern", "false", "fn", "for", "if", "implements", "import", "in", "interface",
  "match", "mut", "null", "own", "pub", "return", "select", "self", "shared", "struct", "test", "true",
  "type", "unsafe", "var", "void", "weak", "while"
]

const types = [
  "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
  "String", "List", "Map", "Set", "Box", "Result", "Task", "Mutex", "Channel", "Error", "Arena"
]

const values = ["None", "Some", "Ok", "Err"]

/// Completions for Uni's keywords, built-in types and `None`/`Some`/`Ok`/`Err`.
export const uniKeywords = keywords.map(label => ({label, type: "keyword"}))
  .concat(types.map(label => ({label, type: "type"})))
  .concat(values.map(label => ({label, type: "constant"})))

/// Snippets for the common declarations and statements.
export const uniSnippets = [
  snippetCompletion("fn ${name}(${params}) {\n\t${}\n}", {label: "fn", detail: "function", type: "keyword"}),
  snippetCompletion("fn main() {\n\t${}\n}", {label: "main", detail: "fn main()", type: "function"}),
  snippetCompletion("struct ${Name} {\n\t${field}: ${Type}\n}", {label: "struct", detail: "declaration", type: "keyword"}),
  snippetCompletion("enum ${Name} {\n\t${Variant}\n}", {label: "enum", detail: "declaration", type: "keyword"}),
  snippetCompletion("interface ${Name} {\n\tfn ${method}(self)\n}", {label: "interface", detail: "declaration", type: "keyword"}),
  snippetCompletion("test \"${name}\" {\n\t${}\n}", {label: "test", detail: "block", type: "keyword"}),
  snippetCompletion("if ${condition} {\n\t${}\n}", {label: "if", detail: "block", type: "keyword"}),
  snippetCompletion("if ${condition} {\n\t${}\n} else {\n\t${}\n}", {label: "if", detail: "/ else block", type: "keyword"}),
  snippetCompletion("if const ${name} = ${value} {\n\t${}\n}", {label: "if const", detail: "unwrap an optional", type: "keyword"}),
  snippetCompletion("for ${item} in ${items} {\n\t${}\n}", {label: "for", detail: "loop", type: "keyword"}),
  snippetCompletion("while ${condition} {\n\t${}\n}", {label: "while", detail: "loop", type: "keyword"}),
  snippetCompletion("match ${value} {\n\t${pattern} => ${result}\n}", {label: "match", detail: "expression", type: "keyword"}),
  snippetCompletion("import ${module}", {label: "import", detail: "module", type: "keyword"})
]

const definitions = {
  VariableDefinition: "variable",
  ConstDefinition: "constant",
  FunctionName: "function",
  TypeDefinition: "type",
  VariantName: "enum",
  ImportAlias: "namespace"
}

const noCompletion = ["String", "CString", "Char", "LineComment", "DocComment"]

// Names declared anywhere in the document. Small and local: the language
// server is the place for real completion.
function localNames(context) {
  let word = context.matchBefore(/\w+/)
  if (!word && !context.explicit) return null
  let tree = syntaxTree(context.state), doc = context.state.doc
  let before = tree.resolveInner(context.pos, -1)
  if (before.name == "." || before.name == "PropertyName") return null
  let seen = new Set(), options = []
  tree.iterate({
    enter(node) {
      let type = definitions[node.name]
      if (!type || options.length >= 500) return
      if (word && node.from == word.from) return
      let label = doc.sliceString(node.from, node.to)
      if (label == "_" || seen.has(label)) return
      seen.add(label)
      options.push({label, type})
    }
  })
  return {from: word ? word.from : context.pos, options, validFor: /^\w*$/}
}

/// A completion source for the names declared in the document.
export const uniLocalCompletion = ifNotIn(noCompletion, localNames)

/// A completion source for keywords, built-in types and snippets.
export const uniKeywordCompletion = ifNotIn(noCompletion.concat(["PropertyName"]), completeFromList(uniSnippets.concat(uniKeywords)))
