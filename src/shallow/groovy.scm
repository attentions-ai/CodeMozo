; Groovy: classes and interfaces, and their methods; functions of a script, as a Gradle build file
(class_definition name: (identifier) @name) @def.class
(function_definition function: [(identifier) (quoted_identifier)] @name) @def.function
(function_declaration function: (identifier) @name) @def.function
; The grammar reads a constructor, `Capstan(int bars) { }`, as a call.
(class_definition
  name: (identifier) @_class
  body: (closure (function_call function: (identifier) @name args: (argument_list (closure) .)) @def.function)
  (#eq? @_class @name))

; `f(x)` and `f x`, `this.f(x)`, and `a.b.f(x)`
(function_call function: (identifier) @name) @call
(juxt_function_call function: (identifier) @name) @call
(function_call function: (dotted_identifier "this" @receiver . (identifier) @name .)) @call
(juxt_function_call function: (dotted_identifier "this" @receiver . (identifier) @name .)) @call
(function_call function: (dotted_identifier (_) @receiver . (identifier) @name .)) @call
(juxt_function_call function: (dotted_identifier (_) @receiver . (identifier) @name .)) @call

(groovy_import import: (qualified_name) @import)

(parameter name: (identifier) @local)
(declaration name: (identifier) @local)
