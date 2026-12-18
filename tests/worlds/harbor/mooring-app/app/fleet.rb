require "mooring_kit"

def dock_all(ships)
  ships.each(&:stop)
end

ship = MooringApp::Ship.new  # => call lib/mooring_app/ship.rb::MooringApp.Ship
ship.sail  # => call lib/mooring_app/ship.rb::MooringApp.Ship.sail; ref ::ship
knot = MooringKit.tie("bowline")  # => call mooring-kit:lib/mooring_kit.rb::MooringKit.self.tie
knot.tighten  # => call mooring-kit:lib/mooring_kit/knot.rb::MooringKit.Knot.tighten; ref ::knot
MooringApp::Ship.launch  # => call lib/mooring_app/ship.rb::MooringApp.Ship.self.launch
MooringKit::Hull.seal  # => call mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull.self.seal
::MooringKit::Rigging.coil  # => call mooring-kit:lib/mooring_kit/parts.rb::MooringKit.Rigging.coil
