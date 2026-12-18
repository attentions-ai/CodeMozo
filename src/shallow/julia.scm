; Julia: functions, short ones as `f(x) = ...`, structs and modules
(function_definition (signature (call_expression . (identifier) @name))) @def.function
(assignment . (call_expression . (identifier) @name)) @def.function
(struct_definition (type_head (identifier) @name)) @def.class
(module_definition name: (identifier) @name) @def.class

(call_expression . (identifier) @name) @call
(call_expression . (field_expression value: (_) @receiver (identifier) @name .)) @call

(call_expression
  . (identifier) @_include
  (argument_list . (string_literal (content) @import))
  (#eq? @_include "include"))

(signature (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)])))
(assignment . (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)])))
