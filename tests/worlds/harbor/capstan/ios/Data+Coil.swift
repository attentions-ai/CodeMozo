import Foundation

// It adds to Foundation's `Data`, which this code does not define.
extension Data {
    func coil() -> Int { count }
}

func wrapped() -> Data {
    return Data()  // ??
}
