(function_declaration
  body: (block
    "{"
    (_)* @function.inside
    "}")) @function.around

(function_signature) @function.around

(closure_expression
  body: (_) @function.inside) @function.around

(test_declaration
  body: (block
    "{"
    (_)* @function.inside
    "}")) @function.around

(struct_declaration
  body: (struct_body
    "{"
    (_)* @class.inside
    "}")) @class.around

(enum_declaration
  body: (enum_body
    "{"
    (_)* @class.inside
    "}")) @class.around

(interface_declaration
  body: (interface_body
    "{"
    (_)* @class.inside
    "}")) @class.around

(comment)+ @comment.around
(doc_comment)+ @comment.around
