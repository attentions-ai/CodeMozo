local wharf = require("wharf")  -- => import wharf-kit:src/wharf/init.lua::M
local Berth = require("dockmaster.berth")  -- => import lua/dockmaster/berth.lua::Berth
local Buoy = require("wharf.buoy")  -- => import wharf-kit:src/wharf/buoy.lua::Buoy
local settings = require("dockmaster.wharf")  -- => import lua/dockmaster/wharf.lua
local harbor = require("wharf.harbor")  -- => import wharf-kit:src/wharf/harbor.lua::harbor
local ledger = require("wharf.ledger")  -- => import wharf-kit:src/wharf/ledger.lua::default
local rigging = require("wharf.rigging")  -- => import wharf-kit:src/wharf/rigging.lua::rigging

local M = {}

local berth = Berth.new(settings.berths)  -- => call lua/dockmaster/berth.lua::Berth.new; ref lua/dockmaster/wharf.lua::berths

function M.setup(opts)
  local boat = wharf.launch(opts.name)  -- => call wharf-kit:src/wharf/init.lua::M.launch
  berth:moor(boat)  -- => ref ::berth; call lua/dockmaster/berth.lua::Berth.moor
  return berth:tender():row(2)  -- => ref ::berth; call lua/dockmaster/berth.lua::Berth.tender; call wharf-kit:src/wharf/dinghy.lua::Dinghy.row
end

function M.boats()
  return berth.boats  -- => ref ::berth; field lua/dockmaster/berth.lua::Berth.boats
end

function M.high(day)
  return rigging.high(day)  -- => ref wharf-kit:src/wharf/rigging.lua::rigging; call wharf-kit:src/wharf/tide.lua::high
end

function M.log(line)
  ledger.write(line)  -- => ref wharf-kit:src/wharf/ledger.lua::default; call wharf-kit:src/wharf/ledger.lua::maker.new.ledger.write
end

function M.marks(list)
  local tied = require("wharf.knots").hitch("line")  -- => import wharf-kit:src/wharf/knots.lua::knots; call wharf-kit:src/wharf/knots.lua::knots.hitch
  return Buoy.count(list), tied, harbor.open("east")  -- => call wharf-kit:src/wharf/buoy.lua::Buoy.count; call wharf-kit:src/wharf/harbor.lua::harbor.open
end

return M
