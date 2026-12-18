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
