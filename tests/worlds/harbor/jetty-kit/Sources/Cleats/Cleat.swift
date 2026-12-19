/// A cleat on a jetty, that a line is made fast to.
public struct Cleat {
    public let turns: Int

    public func holds(_ load: Int) -> Bool {
        return load < turns * 50  // => field ::Cleat.turns
    }
}

/// A cleat with as many turns of line as asked.
public func cleat(_ turns: Int) -> Cleat {  // => ref ::Cleat
    return Cleat(turns: turns)  // => call ::Cleat
}
