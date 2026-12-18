package harbor.capstan

object Capstan {
  def clamp(turns: Int): Int = math.max(turns, 0)
  def walk(step: Int => Int): Int = step(clamp(2))  // => call ::Capstan.clamp
  def haul(n: Int): Int = Rope.coil(n)  // => call jvm/Rope.scala::Rope.coil
}

class Bar(val length: Int) {
  def push(turns: Int): Int = Capstan.clamp(turns) + this.lean(turns) + lean(1)  // => call ::Capstan.clamp; call ::Bar.lean
  def lean(n: Int): Int = n * length  // => field ::Bar.length
}
