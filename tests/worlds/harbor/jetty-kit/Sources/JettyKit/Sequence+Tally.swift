// They add to Swift's own `Sequence` and `Collection`, which this code does not define. A type
// that is a `Sequence` alone gets the first `tally`.
extension Sequence {
    /// How many items the sequence gives.
    public func tally() -> Int {
        return reduce(0) { total, _ in total + 1 }
    }

    /// How many items it gives, twice.
    public func doubleTally() -> Int {
        return tally() * 2  // => call ::Sequence.tally
    }
}

extension Collection {
    /// How many items the collection holds.
    public func tally() -> Int {
        return count
    }
}
