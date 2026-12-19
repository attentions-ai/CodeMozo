defmodule Wharf.Dock do
  @moduledoc "What a place that ships tie up at does."

  @callback moor(ship :: term) :: :ok
end
