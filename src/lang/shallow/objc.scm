; Objective-C: classes and categories, their methods, and C functions
(class_implementation . (identifier) @name) @def.class
(class_interface . (identifier) @name) @def.class
(method_definition (method_type) . (identifier) @name) @def.function
(function_definition declarator: (function_declarator declarator: (identifier) @name)) @def.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @def.function

(call_expression function: (identifier) @name) @call
; `[w spin:1 with:2]` is one call, of `spin:with:`
(message_expression receiver: (_) @receiver . method: (identifier) @name) @call

(preproc_include path: (string_literal (string_content) @import))

(method_parameter (identifier) @local)
(parameter_declaration declarator: (identifier) @local)
(init_declarator declarator: (identifier) @local)
