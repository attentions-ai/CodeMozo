defmodule Harbor.Winch do
  import Harbor.Rope  # => import beam/rope.ex::Harbor.Rope

  def wind(n), do: coil(n)  # => call beam/rope.ex::Harbor.Rope.coil/1
end
