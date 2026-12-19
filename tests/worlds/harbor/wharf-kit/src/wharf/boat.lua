-- A boat, made as most Lua classes are: a table that is the metatable of its objects.
---@class Boat
---@field name string
local Boat = {}
Boat.__index = Boat

---@param name string
---@param load? integer
---@return Boat  -- => ref ::Boat
function Boat.new(name, load)
  local self = setmetatable({}, Boat)  -- => ref ::Boat
  self.name = name  -- => field ::Boat.name
  self.load = load or 0  -- => field ::Boat.load
  return self
end

function Boat:weigh()
  return self.load * 2  -- => field ::Boat.load
end

function Boat:rename(name)
  self.name = name  -- => field ::Boat.name
  return self:weigh()  -- => call ::Boat.weigh
end

Boat.knots = function(speed)
  return speed / 2
end

function Boat:pace(speed)
  local half = Boat.knots(speed)  -- => call ::Boat.knots
  return half + #self.name  -- => field ::Boat.name
end

return Boat
