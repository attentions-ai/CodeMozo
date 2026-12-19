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

/// Whether a new plank holds its own length, made without the compiler's checks.
public func checked(_ length: Int) -> Bool {
    let made = unsafe plank(length)  // => call ::plank
    return made.holds(length)  // => call ::Plank.holds
}

/// A plank, as a boat builder names it.
public typealias Board = Plank  // => ref ::Plank

/// Whether a board bears a weight.
public func bears(_ board: Board, _ weight: Int) -> Bool {  // => ref ::Board
    return board.holds(weight) && Board(length: weight).holds(1)  // => call ::Plank.holds; ref ::Board; call ::Plank
}

/// A stack of planks.
public struct Stack {
    public typealias Layer = Plank  // => ref ::Plank

    public func top() -> Bool {
        return Layer(length: 2).holds(1)  // => field ::Stack.Layer; call ::Plank; call ::Plank.holds
    }
}
