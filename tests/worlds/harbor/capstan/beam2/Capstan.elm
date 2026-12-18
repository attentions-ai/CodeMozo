module Capstan exposing (wind)

import Beam2.Bar as Bar exposing (..)  -- => import beam2/Beam2/Bar.elm
-- Only `tie` comes in: `push` is still the one of Beam2.Bar.
import Beam2.Knot exposing (tie)  -- => import beam2/Beam2/Knot.elm

clamp : Int -> Int
clamp turns = max turns 0

wind : Int -> Int
wind turns =
    let
        spin n = n * 2
    in
    clamp turns + spin 1 + Bar.push 1  -- => call ::clamp; call ::wind.spin; call beam2/Beam2/Bar.elm::push

walk clamp = clamp 2

heave n =
    push n + tie n  -- => call beam2/Beam2/Bar.elm::push; call beam2/Beam2/Knot.elm::tie
