import JettyCleats

/// Whether the lines of a boat hold on a cleat of three turns.
func makeFast(_ load: Int) -> Bool {
    return cleat(3).holds(load)  // => call jetty-kit:Sources/Cleats/Cleat.swift::cleat; call jetty-kit:Sources/Cleats/Cleat.swift::Cleat.holds
}
