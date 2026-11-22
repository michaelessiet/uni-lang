import {LRLanguage, LanguageSupport} from "@codemirror/language"
import {Completion, CompletionSource} from "@codemirror/autocomplete"
import {LRParser} from "@lezer/lr"
import {NodePropSource} from "@lezer/common"

/** The Uni language: a Lezer parser with highlighting, indentation and folding information. */
export declare const uniLanguage: LRLanguage

/** Uni language support: the language, plus completion of keywords, snippets and local names. */
export declare function uni(): LanguageSupport

/** The Lezer parser, without CodeMirror's props (for use with `@lezer/highlight` alone). */
export declare const parser: LRParser

/** The `styleTags` that map the grammar's nodes to highlighting tags. */
export declare const uniHighlighting: NodePropSource

/** Completion of keywords, built-in types and snippets. */
export declare const uniKeywordCompletion: CompletionSource

/** Completion of the names declared in the document. */
export declare const uniLocalCompletion: CompletionSource

/** Keyword, built-in type and constant completions. */
export declare const uniKeywords: readonly Completion[]

/** Snippet completions (`fn`, `struct`, `match`, ...). */
export declare const uniSnippets: readonly Completion[]
