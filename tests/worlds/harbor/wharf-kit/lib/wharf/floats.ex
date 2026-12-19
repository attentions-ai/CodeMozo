defprotocol Wharf.Floats do
  def afloat?(thing)
end

# The module `Wharf.Floats.Wharf.Ship`. Its functions take a ship first.
defimpl Wharf.Floats, for: Wharf.Ship do  # => inherits ::Wharf.Floats; ref lib/wharf/ship.ex::Wharf.Ship
  def afloat?(ship), do: ship.decks > 0  # => overrides ::Wharf.Floats.afloat?/1; field lib/wharf/ship.ex::Wharf.Ship.decks
end
