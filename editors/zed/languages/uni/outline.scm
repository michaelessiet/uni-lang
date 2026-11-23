(doc_comment) @annotation

(struct_declaration
  (visibility_modifier)? @context
  "struct" @context
  name: (identifier) @name) @item

(enum_declaration
  (visibility_modifier)? @context
  "enum" @context
  name: (identifier) @name) @item

(enum_variant
  name: (identifier) @name) @item

(interface_declaration
  (visibility_modifier)? @context
  "interface" @context
  name: (identifier) @name) @item

(type_alias
  (visibility_modifier)? @context
  "type" @context
  name: (identifier) @name) @item

(const_declaration
  (visibility_modifier)? @context
  "const" @context
  name: (identifier) @name) @item

(function_declaration
  (visibility_modifier)? @context
  "async"? @context
  "fn" @context
  name: (identifier) @name
  parameters: (parameters) @context) @item

(function_signature
  "async"? @context
  "fn" @context
  name: (identifier) @name
  parameters: (parameters) @context) @item

(field_declaration
  name: (identifier) @name) @item

(test_declaration
  "test" @context
  name: (string_literal) @name) @item
