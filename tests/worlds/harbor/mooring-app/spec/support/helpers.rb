module SpecHelp
  def self.boat_name
    "app"
  end
end

def new_ship
  MooringApp::Ship.new  # => call lib/mooring_app/ship.rb::MooringApp.Ship
end
