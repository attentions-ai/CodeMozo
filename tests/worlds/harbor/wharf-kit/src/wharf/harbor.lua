-- A module whose table can be called to open a harbor, through its metatable.
local harbor = {}

function harbor.open(name)
  return { name = name }
end

return setmetatable(harbor, {
  __call = function(_, name)
    return harbor.open(name)  -- => call ::harbor.open
  end,
})
