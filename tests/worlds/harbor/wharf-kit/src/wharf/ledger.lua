-- A ledger that a function makes, with functions of its own.
local maker = {}

maker.new = function(name)
  local ledger = {}
  ledger.lines = 0

  ledger.write = function(line)
    return name .. line
  end

  ledger.close = function()
    return ledger.write("end")  -- => call ::maker.new.ledger.write
  end

  return ledger  -- => ref ::maker.new.ledger
end

return maker.new("main")  -- => call ::maker.new
