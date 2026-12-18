; Elm: functions and values, and types
(value_declaration (function_declaration_left . (lower_case_identifier) @name)) @def.function
(type_declaration name: (upper_case_identifier) @name) @def.class
(type_alias_declaration name: (upper_case_identifier) @name) @def.class

(function_call_expr target: (value_expr name: (value_qid . (lower_case_identifier) @name .))) @call
(function_call_expr target: (value_expr name: (value_qid . (upper_case_identifier) @receiver (lower_case_identifier) @name .))) @call

(import_clause moduleName: (upper_case_qid) @import)

(function_declaration_left (lower_pattern (lower_case_identifier) @local))
(anonymous_function_expr (pattern (lower_pattern (lower_case_identifier) @local)))

; `import A.B as B` names the module `B`; `import A.B exposing (..)` brings all its names in bare,
; and `exposing (f, g)` those.
(import_clause moduleName: (upper_case_qid) @import asClause: (as_clause name: (upper_case_identifier) @alias))
(import_clause moduleName: (upper_case_qid) @open exposing: (exposing_list doubleDot: (double_dot)))
(import_clause moduleName: (upper_case_qid) @of exposing: (exposing_list (exposed_value (lower_case_identifier) @exposed)))
