(function () {
/*
Language: Uni
Description: Uni is a compiled language with ownership, string interpolation and no semicolons.
Category: system
*/

/** @type {import("highlight.js").LanguageFn} */
function uni(hljs) {
  const regex = hljs.regex
  const KEYWORD_LIST = [
    "any", "as", "assert", "async", "await", "break", "const", "continue", "defer", "else",
    "enum", "export", "extern", "fn", "for", "if", "implements", "import", "in", "interface", "match",
    "mut", "own", "pub", "return", "shared", "struct", "test", "type", "unsafe", "var",
    "void", "weak", "while"
  ]
  const RELEVANT = {fn: 3, implements: 3, defer: 2, own: 3, shared: 2, weak: 2, mut: 2, unsafe: 2, test: 2, pub: 2}
  const LITERALS = ["true", "false", "null", "None"]
  const TYPES = [
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
    "String", "void", "List", "Map", "Set", "Box", "Result", "Task", "Mutex", "Channel", "Error", "Arena"
  ]
  const BUILT_INS = ["Some", "Ok", "Err", "self"]
  const KEYWORDS = {
    $pattern: /[A-Za-z_]\w*/,
    // The numbers are relevance for auto-detection: words that set Uni apart.
    keyword: KEYWORD_LIST.map(word => RELEVANT[word] ? word + "|" + RELEVANT[word] : word),
    literal: LITERALS,
    type: TYPES,
    built_in: BUILT_INS
  }
  const IDENT = /[A-Za-z_]\w*/
  const NOT_KEYWORD = "(?!(?:" + KEYWORD_LIST.join("|") + ")\\b)"

  const ESCAPE = {scope: "char.escape", match: /\\(?:u\{[0-9a-fA-F]*\}|.)/}
  const FORMAT_SPEC = {scope: "meta", match: /:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})/}
  // `{` ... `}` inside an interpolation: braces pair up, as in
  // "{if ok { "yes" } else { "no" }}".
  const BRACES = {begin: /\{/, end: /\}/, keywords: KEYWORDS, contains: []}
  const INTERPOLATION = {
    scope: "subst",
    begin: /\{/,
    end: /\}/,
    keywords: KEYWORDS,
    contains: []
  }
  const STRING = {
    scope: "string",
    begin: /"/,
    end: /"|$/,
    contains: [ESCAPE, INTERPOLATION]
  }
  // A multi-line string runs to the next three quotes; `"` and `""` are text.
  const MULTILINE_STRING = {
    scope: "string",
    begin: /"""/,
    end: /"""/,
    contains: [ESCAPE, INTERPOLATION]
  }
  const C_STRING = {
    scope: "string",
    begin: /\bc"/,
    end: /"|$/,
    contains: [ESCAPE]
  }
  const CHAR = {scope: "string", match: /'(?:[^'\\\n]|\\(?:u\{[0-9a-fA-F]*\}|.))'/}
  const NUMBER = {
    scope: "number",
    relevance: 0,
    match: /\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b/
  }
  const COMMENT = hljs.COMMENT(/\/\//, /$/, {relevance: 0})
  // Uni's own attributes (SPEC.md section 14) count for more in auto-detection
  // than the `@name` of an annotation or decorator.
  const ATTRIBUTE = {
    scope: "meta",
    variants: [
      {relevance: 4, match: /@(?:blocking|experimental|deprecated|reorder|noinline|inline|export|bench|serial|skip_waits|timeout)\b/},
      {match: /@[A-Za-z_]\w*/}
    ]
  }

  // A name after a dot or before a colon is never a keyword:
  // `token.type`, `items.any(f)`, `Token { type: "x" }`.
  const MEMBER = {
    relevance: 0,
    variants: [
      {match: [/\./, /[a-z_]\w*/, /(?=\()/], scope: {2: "title.function.invoke"}},
      {match: [/\./, /[a-z_]\w*/], scope: {2: "property"}}
    ]
  }
  const FIELD_NAMED_AS_KEYWORD = {
    relevance: 0,
    match: regex.concat("\\b(?:" + KEYWORD_LIST.join("|") + ")\\b", /(?=[ \t]*:)/)
  }
  const RANGE = {relevance: 0, match: /\.\.=?/}

  const FUNCTION_DEFINITION = {
    relevance: 2,
    match: [/\bfn/, /\s+/, IDENT],
    scope: {1: "keyword", 3: "title.function"}
  }
  const TYPE_DEFINITION = {
    match: [/\b(?:struct|enum|interface|type)/, /\s+/, /[A-Z]\w*/],
    scope: {1: "keyword", 3: "title.class"}
  }
  const TEST = {
    relevance: 5,
    match: [/\btest/, /\s+/, /(?=")/],
    scope: {1: "keyword"}
  }
  // `select` is a keyword only before the `{` of a select statement.
  const SELECT = {
    relevance: 5,
    match: [/\bselect/, /(?=[ \t]*\{)/],
    scope: {1: "keyword"}
  }
  // Forms no other common language has: `if const x = ...`, `while const`,
  // `?? return`, and `self` taken as `own self` or `mut self`.
  const DISTINCTIVE = {
    relevance: 5,
    variants: [
      {match: [/\b(?:if|while)/, /[ \t]+/, /const\b/], scope: {1: "keyword", 3: "keyword"}},
      {match: [/\?\?/, /[ \t]+/, /(?:return|break|continue)\b/], scope: {1: "operator", 3: "keyword"}},
      {match: [/(?<=\()(?:own|mut)/, /[ \t]+/, /self\b/], scope: {1: "keyword", 3: "built_in"}}
    ]
  }
  const CALL = {
    relevance: 0,
    match: regex.concat(/\b/, NOT_KEYWORD, /[a-z_]\w*(?=\()/),
    scope: "title.function.invoke"
  }
  const CONSTANT = {relevance: 0, scope: "variable.constant", match: /\b[A-Z][A-Z0-9_]+\b/}
  // A variant or constructor written without its type where a value goes
  // (implicit members): `return Sent`, `== Sending`, `= End`, `=> Other`,
  // `[Info, Warning]`, and a line of a children block that is a name alone.
  // Not ALL_CAPS (a constant), nor a name with a meaning of its own.
  const MEMBER_NAME = "(?!(?:" + [...TYPES, ...LITERALS, ...BUILT_INS].join("|") + ")\\b)[A-Z](?![A-Z0-9_]*\\b)\\w*"
  const VALUE_END = /(?=\s*(?:$|[}),]|\/\/))/
  const IMPLICIT_MEMBER = {
    relevance: 0,
    variants: [
      {match: [/^[ \t]*/, regex.concat(MEMBER_NAME, /(?=[ \t]*(?:\/\/.*)?$)/)], scope: {2: "symbol"}},
      {match: [/\breturn/, /\s+/, regex.concat(MEMBER_NAME, VALUE_END)], scope: {1: "keyword", 3: "symbol"}},
      {match: [/==|!=/, /\s*/, regex.concat(MEMBER_NAME, /(?=\s*(?:$|[{}),&|]|\/\/))/)], scope: {1: "operator", 3: "symbol"}},
      {match: [/=>/, /\s*/, regex.concat(MEMBER_NAME, /(?=\s*(?:$|[,}]|\/\/))/)], scope: {1: "operator", 3: "symbol"}},
      {match: [/(?<![=!<>+\-*\/%&|^])=(?![=>])/, /\s*/, regex.concat(MEMBER_NAME, VALUE_END)], scope: {1: "operator", 3: "symbol"}},
      {match: regex.concat(/(?<=\[(?:\s*[A-Z]\w*\s*,)*\s*)/, MEMBER_NAME, /(?=(?:\s*,\s*[A-Z]\w*)+\s*,?\s*\])/), scope: "symbol"},
      {match: regex.concat(/(?<=\[(?:\s*[A-Z]\w*\s*,)+\s*)/, MEMBER_NAME, /(?=\s*,?\s*\])/), scope: "symbol"}
    ]
  }
  // `Text("Hi")`, `Seconds(5)`: a call of a variant or constructor.
  const CONSTRUCTOR_CALL = {relevance: 0, match: regex.concat(/\b/, MEMBER_NAME, /(?=\()/), scope: "title.class.invoke"}
  // `Counter.increment`: a method of a type used as a value.
  const METHOD_VALUE = {
    relevance: 0,
    match: [regex.concat(/\b/, MEMBER_NAME), /\./, /[a-z_]\w*(?!\s*\()/],
    scope: {1: "title.class", 3: "title.function"}
  }
  const TYPE_NAME = {
    relevance: 0,
    match: regex.concat("\\b(?!(?:" + [...TYPES, ...LITERALS, ...BUILT_INS].join("|") + ")\\b)", /[A-Z]\w*/),
    scope: "title.class"
  }
  const OPERATOR = {
    relevance: 0,
    scope: "operator",
    match: /=>|\?\?|&&|\|\||<<=?|[+\-*]%|[-+*\/%&|^!=<>]=?|[~?]/
  }

  const CODE = [
    COMMENT, C_STRING, MULTILINE_STRING, STRING, CHAR, NUMBER, ATTRIBUTE, RANGE, MEMBER, FIELD_NAMED_AS_KEYWORD,
    FUNCTION_DEFINITION, TYPE_DEFINITION, TEST, SELECT, DISTINCTIVE, IMPLICIT_MEMBER, METHOD_VALUE, CALL, CONSTANT,
    CONSTRUCTOR_CALL, TYPE_NAME, OPERATOR
  ]
  BRACES.contains = [BRACES, ...CODE]
  INTERPOLATION.contains = [FORMAT_SPEC, BRACES, ...CODE]

  return {
    name: "Uni",
    aliases: ["uni"],
    keywords: KEYWORDS,
    illegal: /<\/|#include|\$\w|;\s*$/,
    contains: CODE
  }
}

if (typeof hljs != "undefined") hljs.registerLanguage("uni", uni)
})()
