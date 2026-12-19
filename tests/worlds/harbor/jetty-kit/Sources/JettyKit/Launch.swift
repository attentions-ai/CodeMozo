/// Lends a boat to some work.
public func withBoat<R>(named name: String, _ work: (Boat) -> R) -> R {  // => ref Sources/JettyKit/Boat.swift::Boat
    return work(Boat(name: name))  // => call Sources/JettyKit/Boat.swift::Boat; call Sources/JettyKit/Boat.swift::Boat.constructor
}

/// Lends a boat to some work, and keeps where the work asked for it.
public func withLoggedBoat<R>(named name: String, file: StaticString = #file, line: UInt = #line, _ work: (Boat) -> R) -> R {  // => ref Sources/JettyKit/Boat.swift::Boat
    return withBoat(named: name, work)  // => call ::withBoat
}
