package capstan

class Capstan {
    int bars
    int wind(int turns) {
        return clamp(turns) + rest(turns) + this.rest(1)  // => call ::Capstan.clamp; call ::Capstan.rest
    }
    int rest(int n) { return n * bars }
    static int clamp(int t) { return Math.max(t, 0) }
}
