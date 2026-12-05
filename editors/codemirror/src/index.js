import {parser} from "./parser.js"
import {uniHighlighting} from "./highlight.js"
import {
  LRLanguage, LanguageSupport, indentNodeProp, foldNodeProp, foldInside,
  delimitedIndent, continuedIndent
} from "@codemirror/language"
import {uniKeywordCompletion, uniLocalCompletion, uniKeywords, uniSnippets} from "./complete.js"

const braces = delimitedIndent({closing: "}"})
const parens = delimitedIndent({closing: ")", align: false})
const brackets = delimitedIndent({closing: "]", align: false})
const continued = continuedIndent({except: /^\s*(\}|else\b)/})

/// The Uni language: a Lezer parser with highlighting, indentation and
/// folding information.
export const uniLanguage = LRLanguage.define({
  name: "uni",
  parser: parser.configure({
    props: [
      uniHighlighting,
      indentNodeProp.add({
        "Block StructBody ObjcClassBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList": braces,
        "ArgList ParamList ClosureParams ParenthesizedExpression VariantFields PatternArgs TupleType TuplePattern TupleBinding": parens,
        "ListExpression ArrayType": brackets,
        "VariableDeclaration AssignStatement ExpressionStatement ReturnStatement AssertStatement DeferStatement": continued
      }),
      foldNodeProp.add({
        "Block StructBody ObjcClassBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList ListExpression ArgList": foldInside
      })
    ]
  }),
  languageData: {
    commentTokens: {line: "//"},
    closeBrackets: {brackets: ["(", "[", "{", '"', "'"]},
    indentOnInput: /^\s*(?:[\}\]\)]|else)$/,
    wordChars: "_"
  }
})

/// Uni language support: the language, plus completion of keywords,
/// snippets and the names declared in the document.
export function uni() {
  return new LanguageSupport(uniLanguage, [
    uniLanguage.data.of({autocomplete: uniKeywordCompletion}),
    uniLanguage.data.of({autocomplete: uniLocalCompletion})
  ])
}

export {parser, uniHighlighting, uniKeywordCompletion, uniLocalCompletion, uniKeywords, uniSnippets}
