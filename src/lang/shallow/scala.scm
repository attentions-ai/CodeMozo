; Scala: classes, objects, traits and enums, and the functions in them
(class_definition name: (identifier) @name) @def.class
(object_definition name: (identifier) @name) @def.class
(trait_definition name: (identifier) @name) @def.class
(enum_definition name: (identifier) @name) @def.class
(function_definition name: (identifier) @name) @def.function
(function_declaration name: (identifier) @name) @def.function

(call_expression function: (identifier) @name) @call
(call_expression function: (generic_function function: (identifier) @name)) @call
(call_expression function: (field_expression value: (_) @receiver field: (identifier) @name)) @call

(parameter name: (identifier) @local)
(class_parameter name: (identifier) @local)
(val_definition pattern: (identifier) @local)
(var_definition pattern: (identifier) @local)
