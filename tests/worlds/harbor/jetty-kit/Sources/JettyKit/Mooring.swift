/// What holds a boat at a jetty.
public enum Mooring {
    case free
    case tied(Boat, to: Post)  // => ref Sources/JettyKit/Boat.swift::Boat; ref Sources/JettyKit/Bollard.swift::Post

    /// The boat that the mooring holds, if any.
    public var boat: Boat? {  // => ref Sources/JettyKit/Boat.swift::Boat
        switch self {
        case .free:  // => field ::Mooring.free
            return nil
        case .tied(let boat, to: _):  // => ref ::Mooring.tied
            return boat
        }
    }

    /// How many lines hold the boat.
    public func lines() -> Int {
        if case let .tied(boat, post) = self {  // => ref ::Mooring.tied
            return boat.lines + post.lines  // => field Sources/JettyKit/Boat.swift::Boat.lines; field Sources/JettyKit/Bollard.swift::Post.lines
        }
        return 0
    }

    public static func at(_ post: Post) -> Mooring {  // => ref Sources/JettyKit/Bollard.swift::Post; ref ::Mooring
        return .tied(Boat.dinghy(), to: post)  // => call ::Mooring.tied; call Sources/JettyKit/Boat.swift::Boat.dinghy
    }
}
