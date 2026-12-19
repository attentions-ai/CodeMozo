import XCTest
@testable import JettyKit

final class JettyTests: XCTestCase {
    func testTie() {
        let jetty = Jetty(name: "test")  // => call Sources/JettyKit/Jetty.swift::Jetty; call Sources/JettyKit/Jetty.swift::Jetty.constructor
        let cleat = Cleat(horns: 2)  // => call Sources/JettyKit/Bollard.swift::Cleat; call Sources/JettyKit/Bollard.swift::Cleat.constructor
        XCTAssertTrue(jetty.tie(Boat.dinghy(), to: cleat))  // => call Sources/JettyKit/Boat.swift::Boat.dinghy; call Sources/JettyKit/Jetty.swift::Jetty.tie
        XCTAssertEqual(cleat.load(), 4)  // => call Sources/JettyKit/Post+Load.swift::Post.load
        expectTied(Boat.dinghy(), at: jetty)  // => call Tests/JettyKitTests/XCTestCase+Tie.swift::XCTestCase.expectTied; call Sources/JettyKit/Boat.swift::Boat.dinghy
        self.expectTied(Boat.dinghy(), at: jetty)  // => call Tests/JettyKitTests/XCTestCase+Tie.swift::XCTestCase.expectTied; call Sources/JettyKit/Boat.swift::Boat.dinghy
    }
}
