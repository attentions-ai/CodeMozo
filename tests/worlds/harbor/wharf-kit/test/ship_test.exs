defmodule Wharf.ShipTest do
  use ExUnit.Case

  alias Wharf.Ship  # => import lib/wharf/ship.ex::Wharf.Ship

  test "a new ship has two decks" do
    assert Ship.new("dawn").decks == 2  # => call lib/wharf/ship.ex::Wharf.Ship.new/1; field lib/wharf/ship.ex::Wharf.Ship.decks
  end
end
