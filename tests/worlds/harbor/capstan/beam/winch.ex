defmodule Harbor.Winch do
  import Harbor.Rope

  def wind(n), do: coil(n)  # => call beam/rope.ex::Harbor.Rope.coil
end
