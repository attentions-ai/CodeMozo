package harbor.capstan

object Rope {
  def coil(n: Int): Int = n * 2
}

object Drills {
  test("a knot") {
    def probe(): Int = 2
    probe()  // => call ::Drills.initializer.probe
  }
  probe()
}
