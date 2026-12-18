extension Boat.Crate {  // => ref Sources/JettyKit/Boat.swift::Boat.Crate
    /// A mark on a crate, that says who sealed it.
    public struct Seal {
        public let mark: String

        public init(mark: String) {
            self.mark = mark  // => field ::Boat.Crate.Seal.mark
        }
    }

    /// Whether a crate is too heavy for one line.
    public func heavy() -> Bool {
        return weight > 50  // => field Sources/JettyKit/Boat.swift::Boat.Crate.weight
    }
}
