extension Boat.Crate {  // => ref Sources/JettyKit/Boat.swift::Boat.Crate
    /// Whether a seal holds on this crate.
    public func holds(_ seal: Boat.Crate.Seal) -> Bool {  // => ref Sources/JettyKit/Crate+Seal.swift::Boat.Crate.Seal
        return !heavy() && !seal.mark.isEmpty  // => call Sources/JettyKit/Crate+Seal.swift::Boat.Crate.heavy; field Sources/JettyKit/Crate+Seal.swift::Boat.Crate.Seal.mark
    }
}
