; Julia: functions, short ones as `f(x) = ...`, structs and modules
(function_definition (signature (call_expression . (identifier) @name))) @def.function
(assignment . (call_expression . (identifier) @name)) @def.function
; With `where T` or a return type, as `f(x::T) where T` or `f(x)::Int = ...`
(function_definition (signature [(where_expression . (call_expression . (identifier) @name)) (typed_expression . (call_expression . (identifier) @name))])) @def.function
(assignment . [(where_expression . (call_expression . (identifier) @name)) (typed_expression . (call_expression . (identifier) @name))]) @def.function
; `struct S`, `struct S{T}` and `struct S{T} <: P`
(struct_definition (type_head [
  (identifier) @name
  (parametrized_type_expression . (identifier) @name)
  (binary_expression . [(identifier) @name (parametrized_type_expression . (identifier) @name)])])) @def.class
(module_definition name: (identifier) @name) @def.class

(call_expression . (identifier) @name) @call
(call_expression . (field_expression value: (_) @receiver (identifier) @name .)) @call

(call_expression
  . (identifier) @_include
  (argument_list . (string_literal (content) @import))
  (#eq? @_include "include")) @bare

(signature (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)])))
(signature (_ . (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)]))))
(assignment . (_ . (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)]))))
(assignment . (call_expression (argument_list [(identifier) @local (typed_expression . (identifier) @local)])))

; `using M` and `using M: f` bring names of `M` in bare.
(using_statement (import_path) @open)
(using_statement (selected_import . (_) @open))
