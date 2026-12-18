/// How high the water stands.
public enum Tide: Int {
    case low = 1
    case mid, high

    public var depth: Int {
        switch self {
        case .low:  // => field ::Tide.low
            return 2
        case .mid, .high:  // => field ::Tide.high; field ::Tide.mid
            return rawValue * 3
        }
    }

    public static func at(hour: Int) -> Tide {  // => ref ::Tide
        return hour < 6 ? .low : .high  // => field ::Tide.high; field ::Tide.low; ref ::Tide
    }
}
