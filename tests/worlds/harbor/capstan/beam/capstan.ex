defmodule Harbor.Capstan do
  alias Harbor.Rope

  def wind(turns) when turns > 0, do: clamp(turns) |> rest()  # => call ::Harbor.Capstan.clamp; call ::Harbor.Capstan.rest
  def wind(0), do: 0

  defp clamp(turns), do: max(turns, 0)

  def rest(n) do
    Rope.coil(n) + __MODULE__.size()  # => call beam/rope.ex::Harbor.Rope.coil; call ::Harbor.Capstan.size
  end

  def size, do: 4
end
