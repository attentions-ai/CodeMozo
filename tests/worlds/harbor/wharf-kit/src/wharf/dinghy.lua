local Boat = require("wharf.boat")  -- => import src/wharf/boat.lua::Boat
local tide = require("wharf.tide")  -- => import src/wharf/tide.lua

-- A dinghy is a small boat: its metatable sends what it lacks on to Boat.
local Dinghy = setmetatable({}, { __index = Boat })  -- => inherits src/wharf/boat.lua::Boat
Dinghy.__index = Dinghy

function Dinghy.new(name)  -- => overrides src/wharf/boat.lua::Boat.new
  local self = setmetatable(Boat.new(name, 1), Dinghy)  -- => call src/wharf/boat.lua::Boat.new; ref ::Dinghy
  self.oars = 2
  return self
end

function Dinghy:weigh()  -- => overrides src/wharf/boat.lua::Boat.weigh
  return Boat.weigh(self) + self.oars  -- => call src/wharf/boat.lua::Boat.weigh; field ::Dinghy.oars
end

function Dinghy:row(strokes)
  local turned = self:rename("row")  -- => call src/wharf/boat.lua::Boat.rename
  local pull = function(n)
    return self:weigh() * n  -- => call ::Dinghy.weigh
  end
  return turned + pull(strokes) + tide.ebb(strokes)  -- => call ::Dinghy.row.pull; call src/wharf/tide.lua::ebb
end

return Dinghy
