import XCTest
@testable import JettyKit

/// What every test of a mooring starts from.
class MooringCase: XCTestCase {
    func jetty() -> Jetty {  // => ref Sources/JettyKit/Jetty.swift::Jetty
        return Jetty(name: "test")  // => call Sources/JettyKit/Jetty.swift::Jetty; call Sources/JettyKit/Jetty.swift::Jetty.constructor
    }
}

final class MooringTests: MooringCase {  // => inherits ::MooringCase
    func testAt() {
        expectTied(Boat.dinghy(), at: jetty())  // => call Tests/JettyKitTests/XCTestCase+Tie.swift::XCTestCase.expectTied; call Sources/JettyKit/Boat.swift::Boat.dinghy; call ::MooringCase.jetty
        let queue = Queue(boats: [Boat.dinghy()])  // => call Sources/JettyKit/Queue.swift::Queue; call Sources/JettyKit/Queue.swift::Queue.constructor; call Sources/JettyKit/Boat.swift::Boat.dinghy
        XCTAssertEqual(queue.doubleTally(), 2)  // => call Sources/JettyKit/Sequence+Tally.swift::Sequence.doubleTally
    }
}
