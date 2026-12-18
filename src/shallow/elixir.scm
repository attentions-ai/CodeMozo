; Elixir: modules and the functions and macros in them
(call
  target: (identifier) @_def
  (arguments (alias) @name)
  (#any-of? @_def "defmodule" "defprotocol")) @def.class
(call
  target: (identifier) @_def
  (arguments [
    (identifier) @name
    (call target: (identifier) @name)
    (binary_operator left: (call target: (identifier) @name) operator: "when")
  ])
  (#any-of? @_def "def" "defp" "defmacro" "defmacrop" "defguard" "defguardp" "defdelegate")) @def.function

(call target: (identifier) @name) @call
(call target: (dot left: (_) @receiver right: (identifier) @name)) @call
(binary_operator operator: "|>" right: (identifier) @name) @call
