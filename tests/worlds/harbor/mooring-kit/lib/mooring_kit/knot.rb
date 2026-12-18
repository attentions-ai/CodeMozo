module MooringKit
  class Knot
    attr_reader :name

    def initialize(name)
      @name = name
    end

    def tighten = name.upcase  # => call ::MooringKit.Knot.name

    def each_turn(&) = turns.each(&)  # => call ::MooringKit.Knot.turns

    def turns = [name]  # => call ::MooringKit.Knot.name

    def undo = raise NotImplementedError, "a knot stays tied"
  end
end
