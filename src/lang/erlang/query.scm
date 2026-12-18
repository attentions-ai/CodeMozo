;; Erlang: functions, each clause on its own. A function is its name and how many arguments it
;; takes: `f/1` and `f/2` are two functions.
(fun_decl clause: (function_clause name: (atom) @name args: (expr_args) @params)) @def.function

(call expr: (atom) @name args: (expr_args) @args) @call
(remote module: (remote_module module: (atom) @receiver) fun: (call expr: (atom) @name args: (expr_args) @args)) @call

(pp_include file: (string) @import)
