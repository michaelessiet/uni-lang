// Uni for the Monaco Editor: a Monarch tokenizer and a language configuration.
//
//   import * as monaco from "monaco-editor"
//   import {register} from "./uni.monarch.js"
//   register(monaco)
//   monaco.editor.create(element, {value: source, language: "uni"})

export const languageId = "uni"

export const conf = {
  comments: {lineComment: "//"},
  brackets: [["{", "}"], ["[", "]"], ["(", ")"]],
  autoClosingPairs: [
    {open: "{", close: "}"},
    {open: "[", close: "]"},
    {open: "(", close: ")"},
    {open: '"', close: '"', notIn: ["string", "comment"]},
    {open: "'", close: "'", notIn: ["string", "comment"]}
  ],
  surroundingPairs: [
    {open: "{", close: "}"},
    {open: "[", close: "]"},
    {open: "(", close: ")"},
    {open: '"', close: '"'},
    {open: "'", close: "'"}
  ],
  indentationRules: {
    increaseIndentPattern: /^.*[{(\[][^})\]"']*$/,
    decreaseIndentPattern: /^\s*[})\]]/
  },
  onEnterRules: [
    {beforeText: /^\s*\/\/\/.*$/, action: {indentAction: 0, appendText: "/// "}}
  ],
  folding: {
    markers: {start: /^\s*\/\/\s*#?region\b/, end: /^\s*\/\/\s*#?endregion\b/}
  }
}

export const language = {
  defaultToken: "",
  tokenPostfix: ".uni",

  keywords: [
    "any", "as", "assert", "async", "await", "break", "const", "continue", "defer", "else",
    "enum", "export", "extern", "fn", "for", "if", "implements", "import", "in", "interface", "match",
    "mut", "own", "pub", "return", "shared", "struct", "test", "type", "unsafe", "var",
    "void", "weak", "while"
  ],
  constants: ["true", "false", "null", "None", "self"],
  typeKeywords: [
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
    "String", "List", "Map", "Set", "Box", "Result", "Task", "Mutex", "Channel", "Error", "Arena"
  ],
  operators: [
    "=", "==", "!=", "<", "<=", ">", ">=", "=>", "!", "?", "??", "&&", "||", "&", "|", "^", "~",
    "+", "-", "*", "/", "%", "+%", "-%", "*%", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=",
    "|=", "^=", "<<=", ">>=", "..", "..="
  ],
  symbols: /[=><!~?:&|+\-*\/\^%.]+/,
  escapes: /\\(?:u\{[0-9a-fA-F]*\}|.)/,
  formatSpec: /:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})/,

  brackets: [
    {open: "{", close: "}", token: "delimiter.curly"},
    {open: "[", close: "]", token: "delimiter.square"},
    {open: "(", close: ")", token: "delimiter.parenthesis"}
  ],

  tokenizer: {
    root: [
      {include: "@code"},
      [/[{}]/, "@brackets"]
    ],

    code: [
      [/[ \t\r\n]+/, ""],
      [/\/\/\/.*$/, "comment.doc"],
      [/\/\/.*$/, "comment"],
      [/c"/, "string.quote", "@cstring"],
      [/"""/, "string.quote", "@multiline"],
      [/"/, "string.quote", "@string"],
      [/'(?:[^'\\]|@escapes)'/, "string.char"],
      [/0[xX][0-9a-fA-F_]+/, "number.hex"],
      [/0[bB][01_]+/, "number.binary"],
      [/0[oO][0-7_]+/, "number.octal"],
      [/\d[\d_]*\.\d[\d_]*(?:[eE][+-]?\d+)?/, "number.float"],
      [/\d[\d_]*[eE][+-]?\d+/, "number.float"],
      [/\d[\d_]*/, "number"],
      [/@[A-Za-z_]\w*/, "annotation"],

      // A name after a dot or before a colon is never a keyword:
      // `token.type`, `items.any(f)`, `Token { type: "x" }`.
      [/\.\.=?/, "operator"],
      [/(\.)([a-z_]\w*)(?=\()/, ["delimiter", "function.method"]],
      [/(\.)([a-z_]\w*)/, ["delimiter", "variable.property"]],
      [/(\.)(\d+)/, ["delimiter", "number"]],
      [/[a-z_]\w*(?=[ \t]*:)/, {cases: {"@keywords": "identifier.field", "@constants": "constant", "@typeKeywords": "type", "@default": "identifier"}}],

      [/(fn)(\s+)([A-Za-z_]\w*)/, ["keyword", "", "function.declaration"]],
      [/(struct|enum|interface|type)(\s+)([A-Z]\w*)/, ["keyword", "", "type.declaration"]],

      [/[A-Z][A-Z0-9_]+\b/, {cases: {"@typeKeywords": "type", "@default": "constant"}}],
      [/[A-Z]\w*/, {cases: {"@constants": "constant", "@default": "type"}}],
      [/[a-z_]\w*(?=\()/, {cases: {"@keywords": "keyword", "@default": "function"}}],
      [/[a-z_]\w*/, {cases: {"@keywords": "keyword", "@constants": "constant", "@typeKeywords": "type", "@default": "identifier"}}],

      [/[()\[\]]/, "@brackets"],
      [/[,;]/, "delimiter"],
      [/@symbols/, {cases: {"@operators": "operator", "@default": "delimiter"}}]
    ],

    string: [
      [/"/, "string.quote", "@pop"],
      [/@escapes/, "string.escape"],
      [/\{/, "delimiter.interpolation", "@interpolation"],
      [/[^"\\{]+$/, "string", "@pop"],
      [/[^"\\{]+/, "string"],
      [/\\$/, "string", "@pop"],
      [/\\/, "string"]
    ],

    // A multi-line string runs to the next `"""`; `"` and `""` inside it are text.
    multiline: [
      [/"""/, "string.quote", "@pop"],
      [/@escapes/, "string.escape.multiline"],
      [/\{/, "delimiter.interpolation", "@interpolation"],
      [/[^"\\{]+/, "string.multiline"],
      [/["\\]/, "string.multiline"]
    ],

    cstring: [
      [/"/, "string.quote", "@pop"],
      [/@escapes/, "string.escape"],
      [/[^"\\]+$/, "string", "@pop"],
      [/[^"\\]+/, "string"],
      [/\\$/, "string", "@pop"],
      [/\\/, "string"]
    ],

    // The expression of "{expr}" or "{expr:spec}". Braces inside it pair up:
    // "{if ok { "yes" } else { "no" }}".
    interpolation: [
      [/\}/, "delimiter.interpolation", "@pop"],
      [/@formatSpec/, "string.format"],
      [/\{/, "delimiter.curly", "@braces"],
      {include: "@code"}
    ],

    braces: [
      [/\}/, "delimiter.curly", "@pop"],
      [/\{/, "delimiter.curly", "@push"],
      {include: "@code"}
    ]
  }
}

/// Registers Uni with a Monaco instance: the language id, `.uni` files, the
/// tokenizer and the configuration (comments, brackets, indentation).
export function register(monaco) {
  if (!monaco.languages.getLanguages().some(lang => lang.id == languageId)) {
    monaco.languages.register({
      id: languageId,
      extensions: [".uni"],
      aliases: ["Uni", "uni"],
      mimetypes: ["text/x-uni"]
    })
  }
  return [
    monaco.languages.setMonarchTokensProvider(languageId, language),
    monaco.languages.setLanguageConfiguration(languageId, conf)
  ]
}

export default {languageId, conf, language, register}
