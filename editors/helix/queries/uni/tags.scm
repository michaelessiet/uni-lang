; Symbols for the symbol pickers when no language server is running.
(source_file
  (function_declaration name: (identifier) @definition.function))
(extern_declaration
  (function_signature name: (identifier) @definition.function))
(struct_body
  (function_declaration name: (identifier) @definition.function))
(enum_body
  (function_declaration name: (identifier) @definition.function))
(interface_body
  (function_signature name: (identifier) @definition.function))

(struct_declaration name: (identifier) @definition.struct)
(enum_declaration name: (identifier) @definition.type)
(interface_declaration name: (identifier) @definition.interface)
(type_alias name: (identifier) @definition.type)
(const_declaration name: (identifier) @definition.constant)
