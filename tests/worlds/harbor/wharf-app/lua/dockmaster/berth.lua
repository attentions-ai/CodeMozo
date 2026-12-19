local Boat = require("wharf.boat")  -- => import wharf-kit:src/wharf/boat.lua::Boat
local Dinghy = require("wharf.dinghy")  -- => import wharf-kit:src/wharf/dinghy.lua::Dinghy

local Berth = {}
-- The functions of the kit that a berth uses, under short names
local kit = {
  new_boat = Boat.new,  -- => ref wharf-kit:src/wharf/boat.lua::Boat.new
}
Berth.__index = Berth

function Berth.new(depth)
  return setmetatable({ depth = depth, boats = {} }, Berth)  -- => ref ::Berth
end

---@param boat Boat  -- => ref wharf-kit:src/wharf/boat.lua::Boat
function Berth:moor(boat)
  table.insert(self.boats, boat)  -- => field ::Berth.boats
  return boat:weigh() <= self.depth  -- => call wharf-kit:src/wharf/boat.lua::Boat.weigh; field ::Berth.depth
end

---@return Dinghy  -- => ref wharf-kit:src/wharf/dinghy.lua::Dinghy
function Berth:tender()
  local spare = kit.new_boat("spare")  -- => ref ::kit; call wharf-kit:src/wharf/boat.lua::Boat.new; field ::kit.new_boat
  self:moor(spare)  -- => call ::Berth.moor
  return Dinghy.new("tender")  -- => call wharf-kit:src/wharf/dinghy.lua::Dinghy.new
end

---@param boat? Boat  -- => ref wharf-kit:src/wharf/boat.lua::Boat
function Berth:check(boat)
  return assert(boat, "no boat"):weigh()  -- => call wharf-kit:src/wharf/boat.lua::Boat.weigh
end

function Berth:first()
  ---@type Boat  -- => ref wharf-kit:src/wharf/boat.lua::Boat
  local boat = self.boats[1]  -- => field ::Berth.boats
  return boat:weigh()  -- => call wharf-kit:src/wharf/boat.lua::Boat.weigh
end

return Berth
