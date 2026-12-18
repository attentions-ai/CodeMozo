; Lua: functions, and `function M.f()` or `function M:f()`, which is a member of `M`
(function_declaration name: (identifier) @name) @def.function
(function_declaration name: (dot_index_expression table: (identifier) @owner field: (identifier) @name)) @def.function
(function_declaration name: (method_index_expression table: (identifier) @owner method: (identifier) @name)) @def.function
; `f = function()`, `local f = function()` and `M.f = function()`
(assignment_statement
  (variable_list . name: (identifier) @name)
  (expression_list . value: (function_definition))) @def.function
(assignment_statement
  (variable_list . name: (dot_index_expression table: (identifier) @owner field: (identifier) @name))
  (expression_list . value: (function_definition))) @def.function

(function_call name: (identifier) @name) @call
(function_call name: (dot_index_expression table: (_) @receiver field: (identifier) @name)) @call
(function_call name: (method_index_expression table: (_) @receiver method: (identifier) @name)) @call

(function_call
  name: (identifier) @_require
  arguments: [
    (arguments . (string content: (string_content) @import))
    (string content: (string_content) @import)
  ]
  (#eq? @_require "require"))

(parameters name: (identifier) @local)
(variable_declaration (assignment_statement (variable_list name: (identifier) @local)))
(variable_declaration (variable_list name: (identifier) @local))
(for_generic_clause (variable_list name: (identifier) @local))

; `local rope = require("lib.rope")` names the module `rope`.
(variable_declaration (assignment_statement
  (variable_list . name: (identifier) @alias)
  (expression_list . value: (function_call
    name: (identifier) @_require
    arguments: [
      (arguments . (string content: (string_content) @import))
      (string content: (string_content) @import)
    ])))
  (#eq? @_require "require"))
