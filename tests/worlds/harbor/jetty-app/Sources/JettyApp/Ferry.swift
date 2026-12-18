import JettyKit

/// A boat that is also a bollard: others tie to it.
final class Ferry: Bollard {  // => inherits jetty-kit:Sources/JettyKit/Bollard.swift::Bollard
    let name = "ferry"
    private var ties = 0

    func tie(_ lines: Int) -> Bool {  // => overrides jetty-kit:Sources/JettyKit/Bollard.swift::Bollard.tie
        ties += lines  // => field ::Ferry.ties
        return ties < 4  // => field ::Ferry.ties
    }
}

extension Jetty {  // => ref jetty-kit:Sources/JettyKit/Jetty.swift::Jetty
    /// Ties the boats that a ferry brings, and says how many posts are left.
    func ferry(_ boats: [Boat]) -> Int {  // => ref jetty-kit:Sources/JettyKit/Boat.swift::Boat
        let ferry = Ferry()  // => call ::Ferry
        boats.forEach { _ = ferry.tie($0.lines) }  // => call ::Ferry.tie; field jetty-kit:Sources/JettyKit/Boat.swift::Boat.lines
        return free  // => ref jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.free
    }
}

extension String {
    /// The name of a boat, as a harbor writes it.
    var boatName: String { uppercased() }

    /// Adds as many knots as a line has. Code that cannot see this module calls Swift's own `append`.
    mutating func append(knots: Int) {
        append(String(repeating: "o", count: knots))
    }
}

func board(_ boats: [Boat], at jetty: Jetty) -> String {  // => ref jetty-kit:Sources/JettyKit/Boat.swift::Boat; ref jetty-kit:Sources/JettyKit/Jetty.swift::Jetty
    let names = boats.map { boat in boat.name.boatName }  // => ref ::String.boatName; field jetty-kit:Sources/JettyKit/Boat.swift::Boat.name
    _ = jetty.ferry(boats)  // => call ::Jetty.ferry
    return names.joined(separator: ", ")
}
