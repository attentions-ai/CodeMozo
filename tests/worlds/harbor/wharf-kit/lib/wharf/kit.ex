defmodule Wharf.Kit do
  @moduledoc "`use Wharf.Kit` brings the rope in."

  defmacro __using__(_opts) do
    quote do
      import Wharf.Rope  # => import lib/wharf/rope.ex::Wharf.Rope
    end
  end
end
