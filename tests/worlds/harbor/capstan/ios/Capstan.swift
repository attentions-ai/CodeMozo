import Foundation

func clamp(_ turns: Int) -> Int { max(turns, 0) }

class Capstan {
    let bars: Int
    init(bars: Int) { self.bars = bars }  // => field ::Capstan.bars

    func wind(_ turns: Int) -> Int {
        let done = clamp(turns)  // => call ::clamp
        let more = push(done)  // => call ios/Bar.swift::push
        return more + self.rest(done) + spin()  // => call ::Capstan.rest; call ::Capstan.spin
    }

    func rest(_ n: Int) -> Int { n }
    func spin() -> Int { bars }  // => field ::Capstan.bars
}

func walk(_ handler: (Int) -> Int) -> Int {
    let capstan = Capstan(bars: 4)  // => call ::Capstan; call ::Capstan.constructor
    return handler(capstan.wind(2))  // => call ::Capstan.wind
}
