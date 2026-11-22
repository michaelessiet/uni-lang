; Scopes and definitions for nvim-treesitter (`@local.*`).
[
  (function_declaration)
  (function_signature)
  (test_declaration)
  (closure_expression)
  (block)
  (for_statement)
  (match_arm)
] @local.scope

(function_declaration name: (identifier) @local.definition.function)
(struct_body (function_declaration name: (identifier) @local.definition.method))
(enum_body (function_declaration name: (identifier) @local.definition.method))
(struct_declaration name: (identifier) @local.definition.type)
(enum_declaration name: (identifier) @local.definition.type)
(interface_declaration name: (identifier) @local.definition.type)
(type_alias name: (identifier) @local.definition.type)
(const_declaration name: (identifier) @local.definition.constant)
(field_declaration name: (identifier) @local.definition.field)
(import_item name: (identifier) @local.definition.import)
(import_item alias: (identifier) @local.definition.import)
(import_declaration alias: (identifier) @local.definition.namespace)

(parameter name: (identifier) @local.definition.parameter)
(closure_parameter name: (identifier) @local.definition.parameter)

(variable_declaration pattern: (identifier) @local.definition.var)
(for_statement pattern: (identifier) @local.definition.var)
(let_condition pattern: (identifier) @local.definition.var)
(tuple_binding (identifier) @local.definition.var)

; Names bound by a pattern are snake_case; PascalCase ones are enum variants.
((match_arm pattern: (identifier) @local.definition.var)
  (#match? @local.definition.var "^[a-z_]"))
((variant_pattern (identifier) @local.definition.var)
  (#match? @local.definition.var "^[a-z_]"))
((tuple_pattern (identifier) @local.definition.var)
  (#match? @local.definition.var "^[a-z_]"))
(mut_pattern (identifier) @local.definition.var)

(identifier) @local.reference
(type_identifier) @local.reference
