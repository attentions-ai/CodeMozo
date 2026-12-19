/// The lines that a jetty writes about its boats.
public struct Logbook {
    /// One line of a logbook.
    public struct Entry {
        public let text: String

        public init(text: String) {
            self.text = text  // => field ::Logbook.Entry.text
        }
    }

    public var last: Entry  // => ref ::Logbook.Entry
    public var count: Int

    public init(first: String) {
        self.last = .init(text: first)  // => call ::Logbook.Entry.constructor; field ::Logbook.last
        self.count = 1  // => field ::Logbook.count
    }

    /// Starts the logbook again.
    public mutating func clear() {
        self = .init(first: "")  // => call ::Logbook.constructor
    }

    /// The line that a boat leaves.
    public func entry(for boat: Boat) -> Entry {  // => ref Sources/JettyKit/Boat.swift::Boat; ref ::Logbook.Entry
        let made: Entry = .init(text: boat.name)  // => call ::Logbook.Entry.constructor; field Sources/JettyKit/Boat.swift::Boat.name; ref ::Logbook.Entry
        return made
    }
}
