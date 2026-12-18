/// Lends a boat to some work.
public func withBoat<R>(named name: String, _ work: (Boat) -> R) -> R {  // => ref Sources/JettyKit/Boat.swift::Boat
    return work(Boat(name: name))  // => call Sources/JettyKit/Boat.swift::Boat; call Sources/JettyKit/Boat.swift::Boat.constructor
}
