-- The rigging: what the tide module gives, and more parts that are loaded when they are first used.
local parts = { knots = "wharf.knots" }

local rigging = setmetatable(require("wharf.tide"), {  -- => import src/wharf/tide.lua
  __index = function(_, key)
    return require(parts[key])  -- => ref ::parts
  end,
})

return rigging
