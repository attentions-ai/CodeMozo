; PowerShell: functions, classes and their methods. Names are the same in any case.
(function_statement (function_name) @name) @def.function
(class_statement . (simple_name) @name) @def.class
(class_method_definition (simple_name) @name) @def.function

(command command_name: (command_name) @name) @call
(invokation_expression (variable) @receiver (member_name (simple_name) @name)) @call

(command
  (command_invokation_operator)
  command_name: (command_name_expr (command_name) @import)) @bare
(command
  command_name: (command_name) @_import
  command_elements: (command_elements (generic_token) @import)
  (#match? @_import "^(?i)import-module$")) @bare
