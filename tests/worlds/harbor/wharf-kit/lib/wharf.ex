defmodule Wharf do
  @moduledoc "The wharf, where ships tie up."

  alias Wharf.Ship  # => import lib/wharf/ship.ex::Wharf.Ship

  def open(name), do: Ship.new(name)  # => call lib/wharf/ship.ex::Wharf.Ship.new/1

  def version, do: "1.0"
end
