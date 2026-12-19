import JettyKit

let harbor = Harbor(name: "north")  // => call Sources/JettyApp/Harbor.swift::Harbor; call Sources/JettyApp/Harbor.swift::Harbor.constructor
var boat = Boat(name: "skiff")  // => call jetty-kit:Sources/JettyKit/Boat.swift::Boat; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.constructor
boat.load(Boat.Crate(weight: 4))  // => call jetty-kit:Sources/JettyKit/Boat.swift::Boat.Crate; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.Crate.constructor; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.load; ref ::boat
harbor.berth(boat)  // => call Sources/JettyApp/Harbor.swift::Harbor.berth; ref ::boat; ref ::harbor
let main = Jetty.main  // => field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.main; ref jetty-kit:Sources/JettyKit/Jetty.swift::Jetty
main.tide = Tide.at(hour: 4)  // => call jetty-kit:Sources/JettyKit/Tide.swift::Tide.at; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.tide; ref ::main
if main.rising(), let found = main.boat(named: "skiff") {  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.boat; call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.rising; ref ::main
    print(board([found], at: main))  // => call Sources/JettyApp/Ferry.swift::board; ref ::main
}
let built = Harbor.build(posts: 3)  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.build
print(built.posts.count, harbor.check(Ferry()))  // => call Sources/JettyApp/Ferry.swift::Ferry; call Sources/JettyApp/Harbor.swift::Harbor.check; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.posts; ref ::built; ref ::harbor
let heavy = withBoat(named: "punt") { punt in punt.heavier(than: 2) }  // => call jetty-kit:Sources/JettyKit/Launch.swift::withBoat; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.heavier
let logged = withLoggedBoat(named: "raft") { raft in raft.heavier(than: 3) }  // => call jetty-kit:Sources/JettyKit/Launch.swift::withLoggedBoat; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.heavier
let queue = Queue(boats: [boat])  // => call jetty-kit:Sources/JettyKit/Queue.swift::Queue; call jetty-kit:Sources/JettyKit/Queue.swift::Queue.constructor; ref ::boat
print(queue.tally())  // => call jetty-kit:Sources/JettyKit/Sequence+Tally.swift::Sequence.tally; ref ::queue
