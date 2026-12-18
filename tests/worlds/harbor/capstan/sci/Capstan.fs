module Harbor.Capstan

let clamp turns = max turns 0

type Bar(length: int) =
    member this.Push(n: int) = clamp n + this.Lean 1  // => call ::clamp; call ::Bar.Lean
    member this.Lean(n: int) = n * length

let wind turns =
    let spin n = n * 2
    clamp turns + spin 1  // => call ::clamp; call ::wind.spin

let walk clamp = clamp 2
