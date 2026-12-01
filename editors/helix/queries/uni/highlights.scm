; Highlights for Uni. Helix capture names. Written for Helix 25.07 or newer, where LATER patterns
; win. In older releases the first matching pattern wins and this file
; would have to be reversed.
; GENERATED from editors/tree-sitter-uni/queries/highlights.scm by
; editors/tree-sitter-uni/scripts/sync-editor-queries.py. Do not edit.

; ---------- identifiers ----------

(identifier) @variable

(self) @variable.builtin

; Fields
(field_expression field: (identifier) @variable.other.member)
(field_declaration name: (identifier) @variable.other.member)
(field_initializer name: (identifier) @variable.other.member)

; PascalCase names are types, enum variants and interfaces
((identifier) @type
  (#match? @type "^[A-Z]"))

; UPPER_SNAKE_CASE names are constants
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))

(const_declaration name: (identifier) @constant)

(enum_variant name: (identifier) @constant)

; ---------- types ----------

(type_identifier) @type

((type_identifier) @type.builtin
  (#any-of? @type.builtin
    "i8" "i16" "i32" "i64" "u8" "u16" "u32" "u64" "f32" "f64" "bool" "char" "str"
    "String" "List" "Map" "Set" "Box" "Result" "Error" "Task" "Arena"))

((identifier) @type.builtin
  (#any-of? @type.builtin "String" "List" "Map" "Set" "Box" "Result" "Error" "Task" "Arena"))

(void_type) @type.builtin

(struct_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(type_alias name: (identifier) @type)
(type_parameter name: (identifier) @type)

; ---------- modules ----------

(module_path (identifier) @namespace)
(import_declaration alias: (identifier) @namespace)
(qualified_type module: (identifier) @namespace)

; ---------- functions ----------

(call_expression
  function: (identifier) @function)
(call_expression
  function: (generic_expression value: (identifier) @function))
(call_expression
  function: (field_expression field: (identifier) @function.method))
(call_expression
  function: (generic_expression
    value: (field_expression field: (identifier) @function.method)))

; `Some(x)`, `Shape.Circle(1.0)`
((call_expression
  function: (identifier) @constructor)
  (#match? @constructor "^[A-Z]"))
((call_expression
  function: (field_expression field: (identifier) @constructor))
  (#match? @constructor "^[A-Z]"))

(variant_pattern name: (identifier) @constructor)

((call_expression
  function: (identifier) @function.builtin)
  (#any-of? @function.builtin
    "print" "eprint" "error" "panic" "spawn" "size_of" "ref_count" "same" "alloc" "free"))

(function_declaration name: (identifier) @function)
(function_signature name: (identifier) @function)
(struct_body (function_declaration name: (identifier) @function.method))
(enum_body (function_declaration name: (identifier) @function.method))
(interface_body (function_signature name: (identifier) @function.method))

; ---------- parameters ----------

(parameter name: (identifier) @variable.parameter)
(closure_parameter name: (identifier) @variable.parameter)
(argument name: (identifier) @variable.parameter)

; ---------- attributes ----------

(attribute "@" @attribute)
(attribute name: (identifier) @attribute)

; ---------- literals ----------

(integer_literal) @constant.numeric.integer
(float_literal) @constant.numeric.float
(boolean_literal) @constant.builtin.boolean
(null_literal) @constant.builtin
((identifier) @constant.builtin
  (#eq? @constant.builtin "None"))
(char_literal) @constant.character

(string_literal ["\"" "\"\"\""] @string)
(c_string_literal ["c\"" "\""] @string)
(string_content) @string
(escape_sequence) @constant.character.escape
(format_spec) @string.special

; ---------- comments ----------

(comment) @comment.line
(doc_comment) @comment.line.documentation

; ---------- keywords ----------

[
  "const"
  "var"
  "test"
  "implements"
  "assert"
  "defer"
] @keyword

"fn" @keyword.function

[
  "struct"
  "enum"
  "interface"
  "type"
] @keyword.storage.type

"import" @keyword.control.import
; `pkg` in `import pkg a.b`, `c` and `link` in `import c "m.h" link "m"`
(import_declaration modifier: (identifier) @keyword.control.import)

[
  "mut"
  "own"
  "shared"
  "weak"
  "any"
  "extern"
  "unsafe"
] @keyword.storage.modifier

(visibility_modifier) @keyword.storage.modifier

"return" @keyword.control.return

[
  "if"
  "else"
  "match"
] @keyword.control.conditional

[
  "for"
  "while"
  "in"
  "break"
  "continue"
] @keyword.control.repeat

[
  "async"
  "await"
  "select"
] @keyword.control

"as" @keyword.operator

; ---------- operators and punctuation ----------

[
  "+" "-" "*" "/" "%" "+%" "-%" "*%"
  "==" "!=" "<" "<=" ">" ">="
  "&&" "||" "!" "??" "?"
  "&" "|" "^" "~" "<<" ">>"
  "=" "+=" "-=" "*=" "/=" "%=" "&=" "|=" "^=" "<<=" ">>="
  ".." "..=" "=>"
] @operator

[
  "(" ")" "[" "]" "{" "}"
] @punctuation.bracket

(type_arguments ["<" ">"] @punctuation.bracket)
(type_parameters ["<" ">"] @punctuation.bracket)

[
  "," "." ":" ";"
] @punctuation.delimiter

; `"{expr:spec}"`: the expression between the braces is highlighted as code
(interpolation ["{" "}"] @punctuation.special)

; ---------- Helix ----------

(enum_variant name: (identifier) @type.enum.variant)
