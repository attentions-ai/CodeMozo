defmodule Pier.MixProject do
  use Mix.Project

  def project do
    [app: :pier, version: "0.1.0", deps: deps()]  # => call ::Pier.MixProject.deps/0
  end

  defp deps do
    [{:wharf_kit, path: "../wharf-kit"}]
  end
end
