; Dart: classes, mixins, enums and extensions, and the functions and methods in them
(class_declaration name: (identifier) @name) @def.class
(mixin_declaration (identifier) @name) @def.class
(enum_declaration name: (identifier) @name) @def.class
(extension_declaration name: (identifier) @name) @def.class
(function_declaration signature: (function_signature name: (identifier) @name)) @def.function
(method_declaration signature: (method_signature (function_signature name: (identifier) @name))) @def.function

(call_expression function: (identifier) @name) @call
(call_expression function: (member_expression object: _ @receiver property: (identifier) @name)) @call

(import_specification uri: (configurable_uri (uri (string_literal) @import)))

(formal_parameter name: (identifier) @local)
(initialized_variable_declaration name: (identifier) @local)

; `import 'x.dart' as x` names the file `x`; an import without `as` brings its names in bare.
(import_specification uri: (configurable_uri (uri (string_literal) @import)) alias: (identifier) @alias)
(import_specification uri: (configurable_uri (uri (string_literal) @import)) !alias) @bare
