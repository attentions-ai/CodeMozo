-- A small class library: Object("Name") makes a class, as the class libraries of Lua do.
local function Object(name)
  local class = { name = name }
  class.__index = class
  return setmetatable(class, {
    __call = function(cls, ...)
      return setmetatable({}, cls)
    end,
  })
end

return Object
