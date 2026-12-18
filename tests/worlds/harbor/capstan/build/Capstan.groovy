package capstan

class Capstan {
    final String path = "deck"
    int bars

    Capstan(int bars) { this.bars = bars }

    int wind(int turns) {
        return clamp(turns) + rest(turns) + this.rest(1)  // => call ::Capstan.clamp; call ::Capstan.rest
    }
    int rest(int n) { return n * bars }
    static int clamp(int t) { return Math.max(t, 0) }

    int haul(int n) {
        def twist = { k -> k + 1 }
        return Rope.coil(n) + twist(n)  // => call build/Rope.groovy::Rope.coil
    }

    def "pays out a turn"() {
        expect:
        wind 1  // => call ::Capstan.wind
    }
}
