defmodule Pier do
  @moduledoc "The pier of the town."

  defmodule Gate do
    def open, do: :ok
  end

  # A module inside another one is named after both, and the outer one names it by its last part.
  def start, do: Gate.open()  # => call ::Pier.Gate.open/0
end
