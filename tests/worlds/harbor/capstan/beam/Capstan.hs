module Harbor.Capstan (wind) where

import Data.Maybe (fromMaybe)
import Harbor.Rope  -- => import beam/Harbor/Rope.hs
import qualified Harbor.Rope as R  -- => import beam/Harbor/Rope.hs
-- Only `tie` comes in: `coil` is still the one of Harbor.Rope.
import Harbor.Knot (tie)  -- => import beam/Harbor/Knot.hs

data Capstan = Capstan { bars :: Int }

wind :: Int -> Int
wind turns = clamp turns + spin 1  -- => call ::clamp; call ::wind.spin
  where spin n = n * 2

clamp :: Int -> Int
clamp n = max n 0

walk clamp = clamp 2

haul n = coil n  -- => call beam/Harbor/Rope.hs::coil
lift n = R.coil n  -- => call beam/Harbor/Rope.hs::coil
bind n = tie n  -- => call beam/Harbor/Knot.hs::tie
