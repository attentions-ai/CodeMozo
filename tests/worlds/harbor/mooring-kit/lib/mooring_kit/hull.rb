module MooringKit
  class Hull
    extend Builder  # => ref lib/mooring_kit/parts.rb::MooringKit.Builder
    include Rigging  # => inherits lib/mooring_kit/parts.rb::MooringKit.Rigging

    def self.seal
      new.paint  # => call ::MooringKit.Hull; call lib/mooring_kit/hull/paint.rb::MooringKit.Hull.paint
    end

    class << self
      def fleet
        []
      end
    end

    def size
      self.class.fleet.size  # => call ::MooringKit.Hull.self.fleet
    end
  end
end
