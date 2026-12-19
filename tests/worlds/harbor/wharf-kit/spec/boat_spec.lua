local Boat = require("wharf.boat")  -- => import src/wharf/boat.lua::Boat

describe("Boat", function()
  it("weighs its load", function()
    local boat = Boat.new("skiff", 3)  -- => call src/wharf/boat.lua::Boat.new
    assert.are.equal(6, boat:weigh())  -- => call src/wharf/boat.lua::Boat.weigh
  end)
end)
