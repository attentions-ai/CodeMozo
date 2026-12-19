import JettyCore

/// A jetty: its posts, and the boats tied to them.
open class Jetty {
    public static let main = Jetty(name: "main")  // => call ::Jetty.constructor

    public let name: String
    public var posts: [Post] = []  // => ref Sources/JettyKit/Bollard.swift::Post
    var boats: [String: Boat] = [:]  // => ref Sources/JettyKit/Boat.swift::Boat
    public var tide: Tide = .mid  // => field Sources/JettyKit/Tide.swift::Tide.mid; ref Sources/JettyKit/Tide.swift::Tide
    public var onTie: ((Boat) -> Void)?  // => ref Sources/JettyKit/Boat.swift::Boat

    public var free: Int {
        return posts.count - boats.count  // => field ::Jetty.boats; field ::Jetty.posts
    }

    public init(name: String) {
        self.name = name  // => field ::Jetty.name
    }

    @discardableResult
    public func tie(_ boat: Boat, to post: Post) -> Bool {  // => ref Sources/JettyKit/Boat.swift::Boat; ref Sources/JettyKit/Bollard.swift::Post
        boats[boat.name] = boat  // => field ::Jetty.boats; field Sources/JettyKit/Boat.swift::Boat.name
        onTie?(boat)  // => field ::Jetty.onTie
        return post.tie(boat.lines)  // => call Sources/JettyKit/Bollard.swift::Post.tie; field Sources/JettyKit/Boat.swift::Boat.lines
    }

    public func boat(named name: String) -> Boat? {  // => ref Sources/JettyKit/Boat.swift::Boat
        return boats[name]  // => field ::Jetty.boats
    }

    public func rising() -> Bool {
        return tide == .high  // => field ::Jetty.tide; field Sources/JettyKit/Tide.swift::Tide.high
    }

    open func welcome(_ boat: Boat) -> String {  // => ref Sources/JettyKit/Boat.swift::Boat
        var line: String = "\(boat.name) ties up at \(name)"  // => field ::Jetty.name; field Sources/JettyKit/Boat.swift::Boat.name
        line.append("!")
        return line
    }

    public class func build(posts count: Int) -> Jetty {  // => ref ::Jetty
        let jetty = Jetty(name: "built")  // => call ::Jetty; call ::Jetty.constructor
        for at in 0..<count {
            jetty.posts.append(Post(name: "p\(at)", board: plank(at)))  // => call Sources/JettyCore/Plank.swift::plank; call Sources/JettyKit/Bollard.swift::Post; call Sources/JettyKit/Bollard.swift::Post.constructor; field ::Jetty.posts
        }
        return jetty
    }
}
