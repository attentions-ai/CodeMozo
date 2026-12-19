-- Checks a value, and says which check failed.
local function verify(value, message)
  if not value then
    error("check failed: " .. message)
  end
  return value
end

return verify
