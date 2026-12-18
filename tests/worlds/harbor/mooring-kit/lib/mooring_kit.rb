# Knots, hulls and the log of a mooring.
module MooringKit
  VERSION = "1.0"

  def self.tie(name)
    Knot.new(name)  # => call lib/mooring_kit/knot.rb::MooringKit.Knot; call lib/mooring_kit/knot.rb::MooringKit.Knot.initialize
  end
end
