import Foundation
import JettyKit
import enum JettyKit.Tide  // => import jetty-kit:Sources/JettyKit/Tide.swift::Tide

/// The harbor's own jetty, which welcomes boats by their cargo.
final class Harbor: Jetty {  // => inherits jetty-kit:Sources/JettyKit/Jetty.swift::Jetty
    private var log: [String] = []

    override init(name: String) {
        super.init(name: name)  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.constructor
        onTie = { [weak self] (boat: Boat) in self?.log.append(boat.name) }  // => field ::Harbor.log; ref jetty-kit:Sources/JettyKit/Boat.swift::Boat; field jetty-kit:Sources/JettyKit/Boat.swift::Boat.name; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.onTie
    }

    override func welcome(_ boat: Boat) -> String {  // => overrides jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.welcome; ref jetty-kit:Sources/JettyKit/Boat.swift::Boat
        let base = super.welcome(boat)  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.welcome
        return boat.weight > 10 ? base + "!" : base  // => ref jetty-kit:Sources/JettyKit/Boat.swift::Boat.weight
    }

    func berth(_ boat: Boat) {  // => ref jetty-kit:Sources/JettyKit/Boat.swift::Boat
        guard let post = posts.filter({ $0.strain() < 3 }).first else { return }  // => call jetty-kit:Sources/JettyKit/Bollard.swift::Post.strain; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.posts
        if tie(boat, to: post) {  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.tie
            print(welcome(boat))  // => call ::Harbor.welcome
        }
    }

    func check(_ bollard: Bollard) -> Int {  // => ref jetty-kit:Sources/JettyKit/Bollard.swift::Bollard
        if let cleat = bollard as? Cleat {  // => ref jetty-kit:Sources/JettyKit/Bollard.swift::Cleat
            return cleat.strain()  // => call jetty-kit:Sources/JettyKit/Bollard.swift::Cleat.strain
        }
        if bollard is Post {  // => ref jetty-kit:Sources/JettyKit/Bollard.swift::Post
            return 1
        }
        return bollard.double() ? 2 : 0  // => call jetty-kit:Sources/JettyKit/Post+Load.swift::Bollard.double
    }

    func depth() -> Int {
        switch tide {  // => field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.tide
        case .low:  // => field jetty-kit:Sources/JettyKit/Tide.swift::Tide.low
            return 1
        default:
            return tide.depth  // => field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.tide; ref jetty-kit:Sources/JettyKit/Tide.swift::Tide.depth
        }
    }
}
