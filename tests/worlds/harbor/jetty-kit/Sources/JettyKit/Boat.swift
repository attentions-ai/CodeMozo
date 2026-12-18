/// A boat that ties up at a jetty.
public struct Boat {
    public let name: String
    public var lines: Int
    public var cargo: [Crate] = []  // => ref ::Boat.Crate

    /// What a boat carries.
    public struct Crate {
        public let weight: Int

        public init(weight: Int) {
            self.weight = weight  // => field ::Boat.Crate.weight
        }
    }

    public init(name: String, lines: Int = 2) {
        self.name = name  // => field ::Boat.name
        self.lines = lines  // => field ::Boat.lines
    }

    public static func dinghy() -> Boat {  // => ref ::Boat
        return Boat(name: "dinghy", lines: 1)  // => call ::Boat; call ::Boat.constructor
    }

    public var weight: Int {
        return cargo.reduce(0) { $0 + $1.weight }  // => field ::Boat.Crate.weight; field ::Boat.cargo
    }

    public mutating func load(_ crate: Crate) {  // => ref ::Boat.Crate
        cargo.append(crate)  // => field ::Boat.cargo
    }
}
