/// A plank of a jetty, and the weight it holds.
public struct Plank {
    public let length: Int
    public var worn = false

    public func holds(_ weight: Int) -> Bool {
        return !worn && weight < length * 10  // => field ::Plank.length; field ::Plank.worn
    }

    public mutating func wear() {
        worn = true  // => field ::Plank.worn
    }
}

public func plank(_ length: Int) -> Plank {  // => ref ::Plank
    return Plank(length: length)  // => call ::Plank
}
