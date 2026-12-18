; Haskell: functions and values, data types and classes. An instance holds its functions.
(function name: (variable) @name) @def.function
(bind name: (variable) @name) @def.function
(data_type name: (name) @name) @def.class
(newtype name: (name) @name) @def.class
(class name: (name) @name) @def.class
(instance name: (name) @name) @def.class

(apply function: (variable) @name) @call
(apply function: (qualified module: (module) @receiver id: (variable) @name)) @call

(import module: (module) @import)

(function patterns: (patterns (variable) @local))
(lambda patterns: (patterns (variable) @local))

; `import A.B as M` names the module `M`; an import that is not `qualified` brings its names in bare.
(import module: (module) @import alias: (module) @alias)
(import "qualified"? @not module: (module) @open)
