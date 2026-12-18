; F#: functions, types and their members
(function_or_value_defn (function_declaration_left . (access_modifier)? . (identifier) @name)) @def.function
(type_definition (_ (type_name type_name: (identifier) @name))) @def.class
(named_module name: (long_identifier) @name) @def.class
(module_defn (identifier) @name) @def.class
; An `[<AutoOpen>]` module gives its names to the code around it.
(module_defn (attributes (attribute (simple_type (long_identifier . (identifier) @_auto .)))) (identifier) @open (#eq? @_auto "AutoOpen"))
(member_defn (method_or_prop_defn name: (property_or_ident method: (identifier) @name))) @def.function

(application_expression . (long_identifier_or_op . (identifier) @name .)) @call
(application_expression . (long_identifier_or_op (long_identifier . (identifier) @receiver (identifier) @name .))) @call
; The grammar reads `a + f x` as `(a + f) x`: the callee is the last part.
(application_expression . (infix_expression (long_identifier_or_op . (identifier) @name .) .)) @call
(application_expression . (infix_expression (long_identifier_or_op (long_identifier . (identifier) @receiver (identifier) @name .)) .)) @call

(function_declaration_left (argument_patterns (long_identifier (identifier) @local)))
(primary_constr_args (typed_pattern (identifier_pattern (long_identifier_or_op (identifier) @local))))

; `open A.B` brings the names of the module in bare.
(import_decl (long_identifier) @open)
