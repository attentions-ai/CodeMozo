; R: functions given to a name
(binary_operator lhs: (identifier) @name operator: ["<-" "=" "<<-"] rhs: (function_definition)) @def.function

(call function: (identifier) @name) @call
(call function: (namespace_operator lhs: (identifier) @receiver rhs: (identifier) @name)) @call

(call
  function: (identifier) @_source
  arguments: (arguments . (argument value: (string content: (string_content) @import)))
  (#eq? @_source "source")) @bare

(parameter name: (identifier) @local)
(binary_operator lhs: (identifier) @local operator: ["<-" "="])
