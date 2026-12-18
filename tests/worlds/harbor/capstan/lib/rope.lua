local M = {}

function M.coil(n)
  return n * 2
end

M.splice = function(a, b)
  return M.coil(a) + b  -- => call ::M.coil
end

local knot = function(n)
  return M.splice(n, 1)  -- => call ::M.splice
end

M.tie = function(n)
  return knot(n)  -- => call ::knot
end

return M
