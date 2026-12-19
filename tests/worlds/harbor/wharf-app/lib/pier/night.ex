defmodule Pier.Night do
  alias Wharf.Ship  # => import wharf-kit:lib/wharf/ship.ex::Wharf.Ship
  import Wharf.Rope, only: [coil: 1]  # => import wharf-kit:lib/wharf/rope.ex::Wharf.Rope; import wharf-kit:lib/wharf/rope.ex::Wharf.Rope.coil/1

  defdelegate cast_off(name), to: Wharf.Rope  # => call wharf-kit:lib/wharf/rope.ex::Wharf.Rope.cast_off/1

  def lights(ships) do
    Enum.map(ships, &Ship.label/1)  # => ref wharf-kit:lib/wharf/ship.ex::Wharf.Ship.label/1
    Enum.filter(ships, fn s -> Wharf.Floats.afloat?(s) end)  # => call wharf-kit:lib/wharf/floats.ex::Wharf.Floats.afloat?/1
    Enum.map(ships, &__MODULE__.lamp/1)  # => ref ::Pier.Night.lamp/1
  end

  def lamp(ship), do: coil(ship)  # => call wharf-kit:lib/wharf/rope.ex::Wharf.Rope.coil/1

  def port, do: System.get_env("PIER_PORT", "4000")  # => setting .env::PIER_PORT

  def wait, do: :timer.sleep(10)

  # The module is known only when the code runs.
  def any(mod, ship), do: mod.moor(ship)  # ??
end
