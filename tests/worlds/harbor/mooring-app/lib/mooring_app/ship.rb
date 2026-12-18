module MooringApp
  class Halted < StandardError
  end

  class Ship < MooringKit::Hull  # => inherits mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull
    LOG = MooringKit::Log.new  # => call mooring-kit:lib/mooring_kit/parts.rb::MooringKit.Log

    alias_method :weigh, :size  # => call mooring-kit:lib/mooring_kit/hull.rb::MooringKit.Hull.size

    def sail(speed = default_speed)  # => call ::MooringApp.Ship.default_speed
      LOG.write("sailing")  # => call mooring-kit:lib/mooring_kit/parts.rb::MooringKit.Log.write; ref ::MooringApp.Ship.LOG
      rig  # => call mooring-kit:lib/mooring_kit/parts.rb::MooringKit.Rigging.rig
      speed
    end

    def default_speed
      weigh  # => call ::MooringApp.Ship.weigh
    end

    def stop = raise Halted, "stopped"  # => ref ::MooringApp.Halted

    def self.launch
      build("bow")  # => call mooring-kit:lib/mooring_kit/parts.rb::MooringKit.Builder.build
    end
  end
end
