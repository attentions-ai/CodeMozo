-- What `require("wharf")` gives: the classes of the kit, and a way to launch a boat.
local M = {}

M.Boat = require("wharf.boat")  -- => import src/wharf/boat.lua
M.Dinghy = require("wharf.dinghy")  -- => import src/wharf/dinghy.lua
M.version = "1.0"

function M.launch(name)
  return M.Dinghy.new(name)  -- => call src/wharf/dinghy.lua::Dinghy.new; field ::M.Dinghy; ref ::M
end

return M
