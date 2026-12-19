extension Post {  // => ref Sources/JettyKit/Bollard.swift::Post
    /// How much the post holds now.
    public func load() -> Int {
        return strain() * lines  // => call Sources/JettyKit/Bollard.swift::Post.strain; field Sources/JettyKit/Bollard.swift::Post.lines
    }
}

extension Bollard {  // => ref Sources/JettyKit/Bollard.swift::Bollard
    /// Ties two lines at once.
    public func double() -> Bool {
        return tie(2) && tie(2)  // => call Sources/JettyKit/Bollard.swift::Bollard.tie
    }
}
