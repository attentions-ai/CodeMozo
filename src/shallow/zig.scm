; Zig: functions, and the structs, enums and unions that a constant names
(function_declaration name: (identifier) @name) @def.function
(variable_declaration (identifier) @name [(struct_declaration) (enum_declaration) (union_declaration)]) @def.class

(call_expression function: (identifier) @name) @call
(call_expression function: (field_expression object: (_) @receiver member: (identifier) @name)) @call

(builtin_function
  (builtin_identifier) @_import
  (arguments . (string (string_content) @import))
  (#eq? @_import "@import"))

(parameter name: (identifier) @local)
(variable_declaration (identifier) @local)

; `const rope = @import("rope.zig")` names the file `rope`.
(variable_declaration
  (identifier) @alias
  (builtin_function
    (builtin_identifier) @_import
    (arguments . (string (string_content) @import)))
  (#eq? @_import "@import"))
