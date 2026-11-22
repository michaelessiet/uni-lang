; Scopes
[
  (function_declaration)
  (function_signature)
  (test_declaration)
  (closure_expression)
  (block)
  (for_statement)
  (match_arm)
] @local.scope

; Definitions: a reference to a parameter is highlighted as a parameter.
(parameter name: (identifier) @local.definition.variable.parameter)
(closure_parameter name: (identifier) @local.definition.variable.parameter)

; References
(identifier) @local.reference
