package harbor.wharf

trait Lashing {
    int lashes = 0

    void lash() {
        lashes++  // => field ::Lashing.lashes
    }

    boolean lashed() {
        lashes > 0  // => field ::Lashing.lashes
    }
}
