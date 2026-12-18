; Bash: functions, and the commands that run them
(function_definition name: (word) @name) @def.function

(command name: (command_name (word) @name)) @call

(command
  name: (command_name (word) @_source)
  argument: [(word) @import (string (string_content) @import) (raw_string) @import]
  (#any-of? @_source "source" ".")) @bare
