local knots = setmetatable({}, {
  __index = function(_, key)
    error("no knot " .. key)
  end,
})

knots.bowline = function(rope)
  return rope .. " loop"
end

function knots.hitch(rope)
  return knots.bowline(rope)  -- => ref ::knots; call ::knots.bowline
end

local function wrap(t)
  return t
end

knots = wrap(knots)  -- => ref ::knots; call ::wrap

return knots
