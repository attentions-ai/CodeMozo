package harbor.tug

case class Line(length: Int, knots: Int = 0) {
  def longer(by: Int): Line = Line(length + by, knots)  // => call ::Line; call ::Line.constructor; field ::Line.knots; field ::Line.length; ref ::Line
  def ++(other: Line): Line = longer(other.length)  // => call ::Line.longer; field ::Line.length; ref ::Line
}

sealed trait Cargo

case object Coal extends Cargo  // => inherits ::Cargo

case class Crate(weight: Int) extends Cargo  // => inherits ::Cargo

enum Tide {
  case High, Low

  def strong: Boolean = this == Tide.High  // => field ::Tide.High; ref ::Tide
}
