; OCaml: `let` bindings, modules and classes
(let_binding pattern: (value_name) @name) @def.function
(module_definition (module_binding (module_name) @name)) @def.class
(class_definition (class_binding (class_name) @name)) @def.class
(method_definition (method_name) @name) @def.function

(application_expression function: (value_path . (value_name) @name .)) @call
(application_expression function: (value_path (module_path) @receiver (value_name) @name)) @call

(parameter pattern: (value_pattern) @local)
(fun_expression (parameter pattern: (value_pattern) @local))
(let_binding pattern: (tuple_pattern (value_name) @local))

; `open M` and `include M` bring the names of `M` in bare; `module K = A.B` names it `K`.
(open_module module: (module_path) @open)
(include_module module: (module_path) @open)
(module_definition (module_binding (module_name) @alias body: (module_path) @of))
