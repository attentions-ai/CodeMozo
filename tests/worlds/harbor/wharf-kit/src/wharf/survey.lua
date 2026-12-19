-- This file has its own assert, so assert(...) is a call of it.
local assert = require("wharf.verify")  -- => import src/wharf/verify.lua::verify

local function survey(boat)
  return assert(boat, "no boat")  -- => call src/wharf/verify.lua::verify
end

return survey
