defmodule Harbor.Capstan do
  alias Harbor.Rope  # => import beam/rope.ex::Harbor.Rope

  def wind(turns) when turns > 0, do: clamp(turns) |> rest()  # => call ::Harbor.Capstan.clamp/1; call ::Harbor.Capstan.rest/1
  def wind(0), do: 0

  defp clamp(turns), do: max(turns, 0)

  def rest(n) do
    Rope.coil(n) + __MODULE__.size()  # => call beam/rope.ex::Harbor.Rope.coil/1; call ::Harbor.Capstan.size/0
  end

  def size, do: 4

  # A function is told apart by how many arguments it takes; `\\` makes one more that leaves
  # the argument out, and `|>` gives one.
  def slack(n, by \\ 1), do: n - by
  def haul(n), do: n
  def haul(n, m), do: n + m

  # A type calls nothing.
  @spec pay(integer) :: integer
  def pay(n) do
    slack(n)  # => call ::Harbor.Capstan.slack/1
    haul(n, 2)  # => call ::Harbor.Capstan.haul/2
    n |> haul()  # => call ::Harbor.Capstan.haul/1
    # There is no `size/1`, so this links nothing.
    n |> size()
  end
end
