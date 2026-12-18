module Harbor.Capstan

open Harbor.Rope

let clamp turns = max turns 0

type Bar(length: int) =
    member this.Push(n: int) = clamp n + this.Lean 1  // => call ::Harbor.Capstan.clamp; call ::Harbor.Capstan.Bar.Lean
    member this.Lean(n: int) = n * length

let wind turns =
    let spin n = n * 2
    clamp turns + spin 1  // => call ::Harbor.Capstan.clamp; call ::Harbor.Capstan.wind.spin

let walk clamp = clamp 2

let haul n = coil n  // => call sci/Rope.fs::Harbor.Rope.coil
