let clamp turns = max turns 0

let wind turns =
  let spin n = n * 2 in
  clamp turns + spin 1  (* => call ::clamp; call ::wind.spin *)

module Bar = struct
  let length = 3
  let push n = clamp n + length  (* => call ::clamp *)
end

let walk clamp = clamp 2

let early n = late n  (* ?? *)
let late n = clamp n  (* => call ::clamp *)

open Rope
open Knot
module R = Rope

let haul n = coil n + R.tie n  (* => call beam/rope.ml::coil; call beam/rope.ml::tie *)
let lift n = Rope.coil n  (* => call beam/rope.ml::coil *)
let pull n = tie n  (* ?? *)
