; `fn main` at the top level of a file: uni run FILE
((source_file
  (function_declaration
    name: (identifier) @run))
  (#eq? @run "main")
  (#set! tag uni-main))

; `test "name" { ... }`: uni test --filter "name" FILE
((test_declaration
  "test" @run
  name: (string_literal
    (string_content) @uni_test_name))
  (#set! tag uni-test))
