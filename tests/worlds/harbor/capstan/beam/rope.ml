let coil n = n * 2
let tie n = n + 1

(* `coil'` is another name than `coil`. *)
let coil' n = n * 3
let twist n = coil n + coil' n  (* => call ::coil; call ::coil' *)
