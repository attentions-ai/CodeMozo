import JettyKit

let harbor = Harbor(name: "north")  // => call Sources/JettyApp/Harbor.swift::Harbor; call Sources/JettyApp/Harbor.swift::Harbor.constructor
var boat = Boat(name: "skiff")  // => call jetty-kit:Sources/JettyKit/Boat.swift::Boat; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.constructor
boat.load(Boat.Crate(weight: 4))  // => call jetty-kit:Sources/JettyKit/Boat.swift::Boat.Crate; call jetty-kit:Sources/JettyKit/Boat.swift::Boat.load
harbor.berth(boat)  // => call Sources/JettyApp/Harbor.swift::Harbor.berth
let main = Jetty.main  // => field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.main
main.tide = Tide.at(hour: 4)  // => call jetty-kit:Sources/JettyKit/Tide.swift::Tide.at; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.tide
if main.rising(), let found = main.boat(named: "skiff") {  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.boat; call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.rising
    print(board([found], at: main))  // => call Sources/JettyApp/Ferry.swift::board
}
let built = Harbor.build(posts: 3)  // => call jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.build
print(built.posts.count, harbor.check(Ferry()))  // => call Sources/JettyApp/Ferry.swift::Ferry; call Sources/JettyApp/Harbor.swift::Harbor.check; field jetty-kit:Sources/JettyKit/Jetty.swift::Jetty.posts
