import JettyCore

/// What a boat ties to.
public protocol Bollard: AnyObject {
    var name: String { get }
    func tie(_ lines: Int) -> Bool
}

/// A post on a jetty, standing on a plank.
open class Post: Bollard {  // => inherits ::Bollard
    public let name: String
    public private(set) var lines = 0
    let board: Plank  // => ref Sources/JettyCore/Plank.swift::Plank

    public init(name: String, board: Plank) {  // => ref Sources/JettyCore/Plank.swift::Plank
        self.name = name  // => field ::Post.name
        self.board = board  // => field ::Post.board
    }

    public func tie(_ lines: Int) -> Bool {  // => overrides ::Bollard.tie
        self.lines += lines  // => field ::Post.lines
        return board.holds(self.lines * 100)  // => call Sources/JettyCore/Plank.swift::Plank.holds; field ::Post.board; field ::Post.lines
    }

    open func strain() -> Int {
        return lines  // => field ::Post.lines
    }
}

/// A post with horns, which holds more.
public final class Cleat: Post {  // => inherits ::Post
    let horns: Int

    public init(horns: Int) {
        self.horns = horns  // => field ::Cleat.horns
        super.init(name: "cleat", board: plank(horns * 2))  // => call ::Post.constructor; call Sources/JettyCore/Plank.swift::plank
    }

    public override func strain() -> Int {  // => overrides ::Post.strain
        return super.strain() + horns  // => call ::Post.strain; field ::Cleat.horns
    }
}
