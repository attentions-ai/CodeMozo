-- A module that returns a table of its functions.
local function high(day)
  return day * 2
end

local function low(day)
  return high(day) - 1  -- => call ::high
end

local chart, marks = {}, {}

chart.depth = function(day)
  return marks.read(day)  -- => call ::marks.read
end

marks.read = function(day)
  return day
end

return {
  high = high,
  low = low,
  ebb = function(n)
    return low(n) + 1  -- => call ::low
  end,
}
