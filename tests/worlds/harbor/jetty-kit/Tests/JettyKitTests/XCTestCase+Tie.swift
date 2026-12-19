import XCTest
@testable import JettyKit

// It adds to XCTest's `XCTestCase`, which this code does not define.
extension XCTestCase {
    /// Fails when the jetty does not hold the boat.
    func expectTied(_ boat: Boat, at jetty: Jetty) {  // => ref Sources/JettyKit/Boat.swift::Boat; ref Sources/JettyKit/Jetty.swift::Jetty
        XCTAssertNotNil(jetty.boat(named: boat.name))  // => call Sources/JettyKit/Jetty.swift::Jetty.boat; field Sources/JettyKit/Boat.swift::Boat.name
    }
}
