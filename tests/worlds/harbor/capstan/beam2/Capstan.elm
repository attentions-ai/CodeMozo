module Capstan exposing (wind)

import Beam2.Bar as Bar  -- => import beam2/Beam2/Bar.elm

clamp : Int -> Int
clamp turns = max turns 0

wind : Int -> Int
wind turns =
    let
        spin n = n * 2
    in
    clamp turns + spin 1 + Bar.push 1  -- => call ::clamp; call ::wind.spin; call beam2/Beam2/Bar.elm::push

walk clamp = clamp 2
