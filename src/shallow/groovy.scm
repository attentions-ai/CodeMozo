; Groovy: classes, interfaces and enums, and their methods
(class_declaration name: (identifier) @name) @def.class
(interface_declaration name: (identifier) @name) @def.class
(enum_declaration name: (identifier) @name) @def.class
(method_declaration name: (identifier) @name) @def.function
; `def f(x) { }` in a script, as a Gradle build file
(function_definition name: (identifier) @name) @def.function

(method_invocation !object name: (identifier) @name) @call
(method_invocation object: (_) @receiver name: (identifier) @name) @call

(import_declaration (scoped_identifier) @import)

(formal_parameter name: (identifier) @local)
(variable_declarator name: (identifier) @local)
