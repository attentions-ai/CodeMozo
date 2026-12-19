defmodule Wharf.ShipTest do
  use ExUnit.Case

  alias Wharf.Ship  # => import lib/wharf/ship.ex::Wharf.Ship

  test "a new ship has two decks" do
    assert Ship.new("dawn").decks == 2  # => call lib/wharf/ship.ex::Wharf.Ship.new/1; field lib/wharf/ship.ex::Wharf.Ship.decks
  end

  # A function inside `describe` is the module's own.
  describe "labels" do
    test "a label names the ship" do
      assert label_of("dusk") == "dusk"  # => call ::Wharf.ShipTest.label_of/1
    end

    defp label_of(name), do: Ship.label(Ship.new(name))  # => call lib/wharf/ship.ex::Wharf.Ship.label/1; call lib/wharf/ship.ex::Wharf.Ship.new/1
  end
end
