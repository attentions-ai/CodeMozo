require_relative "support/helpers"

class ShipSpec < MooringKit::Hull  # => inherits mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull
  def check
    SpecHelp.boat_name  # => call spec/support/helpers.rb::SpecHelp.self.boat_name
  end

  def ship
    new_ship  # => call spec/support/helpers.rb::new_ship
  end
end

Patched = Class.new(MooringKit::Hull) do  # => ref mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull
  seal  # => call mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull.self.seal
end
