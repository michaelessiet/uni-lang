; Text objects for Helix (`mif`, `maf`, `]f`, ...).

(function_declaration
  body: (block) @function.inside) @function.around
(function_signature) @function.around
(closure_expression
  body: (_) @function.inside) @function.around

(struct_declaration
  body: (struct_body) @class.inside) @class.around
(enum_declaration
  body: (enum_body) @class.inside) @class.around
(interface_declaration
  body: (interface_body) @class.inside) @class.around

(test_declaration
  body: (block) @test.inside) @test.around

(parameters
  ((_) @parameter.inside . ","? @parameter.around) @parameter.around)
(closure_parameters
  ((_) @parameter.inside . ","? @parameter.around) @parameter.around)
(arguments
  ((_) @parameter.inside . ","? @parameter.around) @parameter.around)
(type_arguments
  ((_) @parameter.inside . ","? @parameter.around) @parameter.around)

[
  (comment)
  (doc_comment)
] @comment.inside

(comment)+ @comment.around
(doc_comment)+ @comment.around

(struct_body
  (field_declaration) @entry.around)
(enum_body
  (enum_variant) @entry.around)
(match_block
  (match_arm
    body: (_) @entry.inside) @entry.around)
(initializer_list
  (field_initializer
    value: (_) @entry.inside) @entry.around)
(initializer_list
  (map_entry
    value: (_) @entry.inside) @entry.around)
