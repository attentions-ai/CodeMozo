local Object = require("wharf.object")  -- => import src/wharf/object.lua::Object

local Buoy = Object("Buoy")  -- => call src/wharf/object.lua::Object

function Buoy:light()
  return self:color() .. "!"  -- => call ::Buoy.color
end

function Buoy:color()
  return "red"
end

function Buoy.count(list)
  return #list
end

return Buoy
