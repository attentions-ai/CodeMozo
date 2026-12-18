; Elixir: modules and the functions and macros in them, told apart by how many arguments they
; take, as `f/2`
(call
  target: (identifier) @_def
  (arguments (alias) @name)
  (#any-of? @_def "defmodule" "defprotocol")) @def.class
(call
  target: (identifier) @_def
  (arguments [
    (identifier) @name
    (call target: (identifier) @name (arguments)? @params)
    (binary_operator left: (call target: (identifier) @name (arguments)? @params) operator: "when")
  ])
  (#any-of? @_def "def" "defp" "defmacro" "defmacrop" "defguard" "defguardp" "defdelegate")) @def.function

(call target: (identifier) @name (arguments)? @args) @call
; A type, as `@spec status(t) :: integer`, calls nothing.
(unary_operator
  operator: "@"
  operand: (call target: (identifier) @_attr)
  (#any-of? @_attr "spec" "type" "typep" "opaque" "callback" "macrocallback")) @skip
(call target: (dot left: (_) @receiver right: (identifier) @name) (arguments)? @args) @call
(binary_operator operator: "|>" right: (identifier) @name) @call

; `import M` brings the names of `M` in bare; `alias A.B` names it `B`, and `alias A.B, as: C` names it `C`.
(call target: (identifier) @_import (arguments . (alias) @open) (#eq? @_import "import"))
(call
  target: (identifier) @_alias
  (arguments . (alias) @of . (keywords (pair key: (keyword) @_as value: (alias) @alias)))
  (#eq? @_alias "alias")
  (#match? @_as "^as:"))
(call target: (identifier) @_alias (arguments . (alias) @of @last .) (#eq? @_alias "alias"))
