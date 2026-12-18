package harbor.tug

trait Pulling {
  def pull(line: Line): Int = line.length * 2  // => field src/main/scala/harbor/tug/Line.scala::Line.length; ref src/main/scala/harbor/tug/Line.scala::Line
}

class Tug(val name: String, power: Int) extends Hull(power * 2) with Pulling {  // => call src/main/scala/harbor/tug/Vessel.scala::Hull.constructor; inherits ::Pulling; inherits src/main/scala/harbor/tug/Vessel.scala::Hull
  private var towed = 0

  def this(name: String) = this(name, 10)  // => call ::Tug.constructor

  def tow(load: Int): Int = {  // => overrides src/main/scala/harbor/tug/Vessel.scala::Vessel.tow
    towed += load  // => field ::Tug.towed
    power - load + size  // => field ::Tug.power; ref src/main/scala/harbor/tug/Vessel.scala::Hull.size
  }

  override def moor(): String = {  // => overrides src/main/scala/harbor/tug/Vessel.scala::Vessel.moor
    Tug.launched += 1  // => field ::Tug.launched
    super.moor() + name  // => call src/main/scala/harbor/tug/Vessel.scala::Vessel.moor; field ::Tug.name
  }

  def towAll(lines: List[Line]): Int = lines.map(l => pull(l)).sum  // => call ::Pulling.pull; ref src/main/scala/harbor/tug/Line.scala::Line
}

object Tug {
  var launched = 0

  def of(name: String, power: Int = 5): Tug = new Tug(name, power)  // => call ::Tug; call ::Tug.constructor; ref ::Tug
}
