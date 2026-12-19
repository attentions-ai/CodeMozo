/// The boats that wait for a jetty, in turn.
public struct Queue: Sequence {
    public var boats: [Boat]  // => ref Sources/JettyKit/Boat.swift::Boat

    public init(boats: [Boat]) {  // => ref Sources/JettyKit/Boat.swift::Boat
        self.boats = boats  // => field ::Queue.boats
    }

    public func makeIterator() -> IndexingIterator<[Boat]> {  // => ref Sources/JettyKit/Boat.swift::Boat
        return boats.makeIterator()  // => field ::Queue.boats
    }

    /// How many boats wait.
    public func length() -> Int {
        return tally()  // => call Sources/JettyKit/Sequence+Tally.swift::Sequence.tally
    }
}
