module MooringKit
  module Builder
    def build(name)
      Knot.new(name)  # => call lib/mooring_kit/knot.rb::MooringKit.Knot; call lib/mooring_kit/knot.rb::MooringKit.Knot.initialize
    end
  end

  module Rigging
    def rig
      Rigging.coil  # => call ::MooringKit.Rigging.coil
    end

    module_function

    def coil
      "coil"
    end
  end

  class Log
    def write(text)
      text
    end
  end
end
