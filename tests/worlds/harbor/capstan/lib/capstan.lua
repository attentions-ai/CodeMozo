-- A capstan: the drum a crew walks around to wind a rope.
local rope = require("lib.rope")  -- => import lib/rope.lua::M
local Capstan = {}

local function clamp(turns)
  return math.max(turns, 0)
end

function Capstan.new(bars)
  return setmetatable({ bars = bars }, { __index = Capstan })  -- => ref ::Capstan
end

function Capstan:wind(turns)
  local done = clamp(turns)  -- => call ::clamp
  rope.coil(done)  -- => call lib/rope.lua::M.coil
  return self:rest(done) + Capstan.size()  -- => call ::Capstan.rest; call ::Capstan.size
end

function Capstan:rest(n)
  return n
end

function Capstan.size()
  return 4
end

function Capstan.each(clamp)
  return clamp(1)
end

return Capstan
