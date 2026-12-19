defmodule Wharf.Rope do
  def cast_off(name), do: tie(name, :loose)  # => call ::Wharf.Rope.tie/2

  def coil(n), do: n * 2

  # Two clauses of one function: `tie/2` is where the first one is.
  defp tie(name, :loose), do: {name, :loose}
  defp tie(name, knot) when is_atom(knot), do: {name, knot}

  # Each branch is read, not only the first one.
  def splice(knot) do
    case knot do
      :loose -> coil(1)  # => call ::Wharf.Rope.coil/1
      _ -> tie(knot, :tight)  # => call ::Wharf.Rope.tie/2
    end
  end

  def mend(name) do
    with {:ok, knot} <- check(name) do  # => call ::Wharf.Rope.check/1
      tie(name, knot)  # => call ::Wharf.Rope.tie/2
    else
      :frayed -> coil(2)  # => call ::Wharf.Rope.coil/1
      _ -> cast_off(name)  # => call ::Wharf.Rope.cast_off/1
    end
  end

  def haul(name) do
    check(name)  # => call ::Wharf.Rope.check/1
  rescue
    _ -> coil(3)  # => call ::Wharf.Rope.coil/1
  end

  def sort(knots) do
    Enum.map(knots, fn
      :loose -> coil(4)  # => call ::Wharf.Rope.coil/1
      knot -> tie(knot, :tight)  # => call ::Wharf.Rope.tie/2
    end)
  end

  # A value is read even when its pattern binds nothing, and a test of `cond` is code.
  def stow(name) do
    _ = coil(5)  # => call ::Wharf.Rope.coil/1
    with true <- knotted?(name),  # => call ::Wharf.Rope.knotted?/1
         {:ok, knot} <- check(name) do  # => call ::Wharf.Rope.check/1
      knot
    end
    cond do
      knotted?(name) -> coil(6)  # => call ::Wharf.Rope.knotted?/1; call ::Wharf.Rope.coil/1
      true -> name
    end
  end

  defp knotted?(name), do: name == :tight

  # A function that `if` defines while the module compiles is the module's own.
  if Code.ensure_loaded?(:crypto) do
    def seal(name), do: tie(name, :sealed)  # => call ::Wharf.Rope.tie/2
  else
    def seal(name), do: name
  end

  def wrap(name), do: seal(name)  # => call ::Wharf.Rope.seal/1

  # A capture of code in brackets calls what it names, and so does the code in a sigil.
  def count(knots), do: Enum.count(knots, &(not knotted?(&1)))  # => call ::Wharf.Rope.knotted?/1
  def show(knot), do: ~s(<b>#{coil(knot)}</b>)  # => call ::Wharf.Rope.coil/1
  defp check(name), do: {:ok, name}
end
