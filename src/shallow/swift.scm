; Swift: classes, structs, enums, actors, extensions and protocols, and the functions in them
(class_declaration name: (type_identifier) @name) @def.class
; `extension T` adds to a type that may be defined elsewhere.
(class_declaration name: (user_type (type_identifier) @name)) @def.class @extends
(protocol_declaration name: (type_identifier) @name) @def.class
(function_declaration name: (simple_identifier) @name) @def.function
(protocol_function_declaration name: (simple_identifier) @name) @def.function
(init_declaration "init" @name) @def.function

(call_expression . (simple_identifier) @name) @call
(call_expression . (navigation_expression
  target: (_) @receiver
  suffix: (navigation_suffix suffix: (simple_identifier) @name))) @call

; The grammar reads `a + b.c(1)` as a call of `a + b.c`: the callee is its right side.
(call_expression . (_ rhs: (simple_identifier) @name) . (call_suffix)) @call
(call_expression . (_ rhs: (navigation_expression
  target: (_) @receiver
  suffix: (navigation_suffix suffix: (simple_identifier) @name))) . (call_suffix)) @call

(parameter name: (simple_identifier) @local)
(property_declaration name: (pattern bound_identifier: (simple_identifier) @local))
