package harbor.towage

import harbor.tug.{Fleet, Line, Tug, Vessel => Boat}  // => import tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet; import tug-kit:src/main/scala/harbor/tug/Line.scala::Line; import tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug; import tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel
import harbor.tug.Tug.of  // => import tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.of
import harbor.tug.berth  // => import tug-kit:src/main/scala/harbor/tug/syntax.scala::berth
import harbor.tug.rich.slack  // => import tug-kit:src/main/scala/harbor/tug/rich.scala::rich.slack

class Dispatch(fleet: List[Tug]) {  // => ref tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug
  private val spare = of("Spare", 3)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.of

  def send(boat: Boat, line: Line): Int = {  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line; ref tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel
    val tug = new Tug("Bow")  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug; call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.constructor
    tug.tow(line.length) + boat.tow(1)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; call tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel.tow; field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.length
  }

  def towed(): Int = fleet.map(t => t.tow(2)).sum  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; field ::Dispatch.fleet
  def sizes: List[Int] = fleet.map(_.size)  // => field ::Dispatch.fleet; ref tug-kit:src/main/scala/harbor/tug/Vessel.scala::Hull.size

  def total: Int = {
    var sum = 0
    for (t <- fleet) sum += t.tow(1)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; field ::Dispatch.fleet
    sum
  }

  def knots(lines: List[Line]): List[Int] = for {  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line
    t <- fleet  // => field ::Dispatch.fleet
    l <- lines if l.length > t.size  // => field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.length; ref tug-kit:src/main/scala/harbor/tug/Vessel.scala::Hull.size
  } yield l.knots + t.tow(1)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; field tug-kit:src/main/scala/harbor/tug/Line.scala::Line.knots

  def retie(line: Line): Line = line.copy(knots = 2)  // => ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line
  def eased(n: Int): Int = slack(n)  // => call tug-kit:src/main/scala/harbor/tug/rich.scala::rich.slack
  def spliced(a: Line, b: Line): Line = a ++ b  // => call tug-kit:src/main/scala/harbor/tug/Line.scala::Line.++; ref tug-kit:src/main/scala/harbor/tug/Line.scala::Line
  def spareBerth: String = spare.berth(2)  // => call tug-kit:src/main/scala/harbor/tug/syntax.scala::berth; field ::Dispatch.spare
  def flag: Int = Fleet.flagship.tow(3)  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; field tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet.flagship; ref tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet
}
