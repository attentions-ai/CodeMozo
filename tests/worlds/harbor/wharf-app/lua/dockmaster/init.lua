local wharf = require("wharf")  -- => import wharf-kit:src/wharf/init.lua::M
local Berth = require("dockmaster.berth")  -- => import lua/dockmaster/berth.lua::Berth

local M = {}

local berth = Berth.new(4)  -- => call lua/dockmaster/berth.lua::Berth.new

function M.setup(opts)
  local boat = wharf.launch(opts.name)  -- => call wharf-kit:src/wharf/init.lua::M.launch
  berth:moor(boat)  -- => ref ::berth; call lua/dockmaster/berth.lua::Berth.moor
  return berth:tender():row(2)  -- => ref ::berth; call lua/dockmaster/berth.lua::Berth.tender; call wharf-kit:src/wharf/dinghy.lua::Dinghy.row
end

function M.boats()
  return berth.boats  -- => ref ::berth; field lua/dockmaster/berth.lua::Berth.boats
end

return M
