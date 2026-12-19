-- What `require("wharf")` gives: the classes of the kit, and a way to launch a boat.
local M = {}

M.Boat = require("wharf.boat")  -- => import src/wharf/boat.lua::Boat
M.Dinghy = require("wharf.dinghy")  -- => import src/wharf/dinghy.lua::Dinghy
M.version = "1.0"
M.tides = {}

M.tides.next = function(day)
  return day + 1
end

function M.tides.after(day)
  return M.tides.next(day) + 1  -- => call ::M.tides.next
end

function M.launch(name)
  return M.Dinghy.new(name)  -- => call src/wharf/dinghy.lua::Dinghy.new; field ::M.Dinghy; ref ::M
end

return M
