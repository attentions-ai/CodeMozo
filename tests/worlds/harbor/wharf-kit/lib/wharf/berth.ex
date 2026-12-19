defmodule Wharf.Berth do
  @behaviour Wharf.Dock  # => inherits lib/wharf/dock.ex::Wharf.Dock

  import Wharf.Rope  # => import lib/wharf/rope.ex::Wharf.Rope

  @impl true
  def moor(ship), do: coil(ship)  # => overrides lib/wharf/dock.ex::Wharf.Dock.moor/1; call lib/wharf/rope.ex::Wharf.Rope.coil/1
end
