package harbor.capstan

object Capstan {
  def clamp(turns: Int): Int = math.max(turns, 0)
  def walk(step: Int => Int): Int = step(clamp(2))  // => call ::Capstan.clamp
}

class Bar(val length: Int) {
  def push(turns: Int): Int = Capstan.clamp(turns) + this.lean(turns) + lean(1)  // => call ::Capstan.clamp; call ::Bar.lean
  def lean(n: Int): Int = n * length
}
