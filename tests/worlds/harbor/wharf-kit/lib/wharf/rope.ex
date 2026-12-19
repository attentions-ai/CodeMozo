defmodule Wharf.Rope do
  def cast_off(name), do: tie(name, :loose)  # => call ::Wharf.Rope.tie/2

  def coil(n), do: n * 2

  # Two clauses of one function: `tie/2` is where the first one is.
  defp tie(name, :loose), do: {name, :loose}
  defp tie(name, knot) when is_atom(knot), do: {name, knot}
end
