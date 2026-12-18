package harbor.towage

import harbor.tug.*
import Harbor._  // => import src/main/scala/harbor/towage/Barge.scala::Harbor

object Cargoes {
  def weigh(cargo: Cargo): Int = cargo match {  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Cargo
    case Coal => 1  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Coal
    case Crate(w) => w  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Crate
  }

  def check(any: Any): Int = any match {
    case t: Tug => t.tow(1)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; ref tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug
    case l: Line if l.knots > 0 => l.length  // => field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.knots; field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.length; ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line
    case _ => 0
  }

  def rig(line: Towline[Int]): Line = line.longer(spareLine.knots)  // => call tug-kit:src/main/scala/harbor/tug/Line.scala::Line.longer; field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.knots; ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line; ref tug-kit:src/main/scala/harbor/tug/package.scala::Towline; ref tug-kit:src/main/scala/harbor/tug/package.scala::spareLine

  def readied(): Int = ready() + 1  // => call src/main/scala/harbor/towage/Barge.scala::Harbor.ready

  def rising(tide: Tide): Boolean = tide == Tide.High || Fleet.tide().strong  // => call tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet.tide; field tug-kit:src/main/scala/harbor/tug/Line.scala::Tide.High; ref tug-kit:src/main/scala/harbor/tug/Line.scala::Tide; ref tug-kit:src/main/scala/harbor/tug/Line.scala::Tide.strong
}
