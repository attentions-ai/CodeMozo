defmodule Wharf.Ship do
  @moduledoc "A ship at the wharf."

  alias Wharf.Rope  # => import lib/wharf/rope.ex::Wharf.Rope

  defstruct [:name, decks: 2]

  def new(name), do: %__MODULE__{name: name}  # => call ::Wharf.Ship; field ::Wharf.Ship.name

  # `\\` gives a default, so this is `sail/1` and `sail/2`.
  def sail(%__MODULE__{} = ship, knots \\ 10) do  # => ref ::Wharf.Ship
    Rope.cast_off(ship.name)  # => call lib/wharf/rope.ex::Wharf.Rope.cast_off/1; field ::Wharf.Ship.name
    {ship, knots}
  end

  def label(%__MODULE__{name: name, decks: decks}), do: "#{name}/#{decks}"  # => ref ::Wharf.Ship; field ::Wharf.Ship.name; field ::Wharf.Ship.decks

  defmodule Hull do
    def patch(n), do: n + 1
  end

  def repair(%Wharf.Ship{} = ship) do  # => ref ::Wharf.Ship
    Hull.patch(ship.decks)  # => call ::Wharf.Ship.Hull.patch/1; field ::Wharf.Ship.decks
    __MODULE__.label(ship)  # => call ::Wharf.Ship.label/1
  end

  def rename(%__MODULE__{} = ship, name), do: %{ship | name: name}  # => ref ::Wharf.Ship; field ::Wharf.Ship.name
end
