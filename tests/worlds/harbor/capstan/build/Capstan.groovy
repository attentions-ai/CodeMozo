package capstan

class Capstan {
    final String path = "deck"
    int bars

    Capstan(int bars) { this.bars = bars }  // => field ::Capstan.bars

    int wind(int turns) {
        return clamp(turns) + rest(turns) + this.rest(1)  // => call ::Capstan.clamp; call ::Capstan.rest
    }
    int rest(int n) { return n * bars }  // => field ::Capstan.bars
    static int clamp(int t) { return Math.max(t, 0) }

    int haul(int n) {
        def twist = { k -> k + 1 }
        return Rope.coil(n) + twist(n)  // => call build/Rope.groovy::Rope.coil
    }

    // Groovy sees the classes of Java.
    int hold(int n) {
        return Pawl.lock(n)  // => call build/Pawl.java::Pawl.lock
    }

    def "pays out a turn"() {
        expect:
        wind 1  // => call ::Capstan.wind
    }
}
