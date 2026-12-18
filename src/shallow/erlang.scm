; Erlang: functions, each clause on its own
(fun_decl clause: (function_clause name: (atom) @name)) @def.function

(call expr: (atom) @name) @call
(remote module: (remote_module module: (atom) @receiver) fun: (call expr: (atom) @name)) @call

(pp_include file: (string) @import)
