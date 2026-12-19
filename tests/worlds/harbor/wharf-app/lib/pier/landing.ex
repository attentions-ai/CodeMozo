defmodule Pier.Landing do
  alias Wharf.{Ship, Rope}  # => import wharf-kit:lib/wharf/ship.ex::Wharf.Ship; import wharf-kit:lib/wharf/rope.ex::Wharf.Rope
  alias Wharf.Berth, as: Slot  # => import wharf-kit:lib/wharf/berth.ex::Wharf.Berth
  use Wharf.Kit  # => import wharf-kit:lib/wharf/kit.ex::Wharf.Kit; call wharf-kit:lib/wharf/kit.ex::Wharf.Kit.__using__/1

  def land(name) do
    ship = Wharf.open(name)  # => call wharf-kit:lib/wharf.ex::Wharf.open/1
    IO.puts(ship.name)  # => field wharf-kit:lib/wharf/ship.ex::Wharf.Ship.name
    ship |> Ship.sail() |> settle()  # => call wharf-kit:lib/wharf/ship.ex::Wharf.Ship.sail/1; call ::Pier.Landing.settle/1
    Slot.moor(ship)  # => call wharf-kit:lib/wharf/berth.ex::Wharf.Berth.moor/1
    Rope.coil(2)  # => call wharf-kit:lib/wharf/rope.ex::Wharf.Rope.coil/1
    # What `use` brings in is made by code that runs while it compiles: this links nothing.
    coil(3)
  end

  # A call is on the line where its name is written.
  def drift(name) do
    name
    |> Wharf.open()  # => call wharf-kit:lib/wharf.ex::Wharf.open/1
    |> Ship.sail()  # => call wharf-kit:lib/wharf/ship.ex::Wharf.Ship.sail/1
    |> settle  # => call ::Pier.Landing.settle/1
  end

  defp settle({ship, _knots}), do: Wharf.Ship.label(ship)  # => call wharf-kit:lib/wharf/ship.ex::Wharf.Ship.label/1

  def name_of(%Ship{name: name}), do: name  # => ref wharf-kit:lib/wharf/ship.ex::Wharf.Ship; field wharf-kit:lib/wharf/ship.ex::Wharf.Ship.name

  def bigger(%Ship{} = ship), do: %{ship | decks: ship.decks + 1}  # => ref wharf-kit:lib/wharf/ship.ex::Wharf.Ship; field wharf-kit:lib/wharf/ship.ex::Wharf.Ship.decks
end
