package harbor.towage

import harbor.sail.{Knots, Sail as Canvas}  // => import sail-kit:src/main/java/harbor/sail/Knots.java::Knots; import sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail
import harbor.tug.{Hull, Vessel}  // => import tug-kit:src/main/scala/harbor/tug/Vessel.scala::Hull; import tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel

class Barge(load: Int) extends Hull(load) {  // => call tug-kit:src/main/scala/harbor/tug/Vessel.scala::Hull.constructor; inherits tug-kit:src/main/scala/harbor/tug/Vessel.scala::Hull
  def tow(by: Int): Int = load + by + Knots.tie("bow")  // => call sail-kit:src/main/java/harbor/sail/Knots.java::Knots.tie; field ::Barge.load; overrides tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel.tow
  def rig(): Canvas = Canvas.of("jib").hoist()  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.of; ref sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail
}

object Harbor {
  import harbor.tug.Fleet._  // => import tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet

  val pilot: Vessel = new Vessel {  // => inherits tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel; ref ::Harbor.Vessel$14; ref tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel
    def tow(load: Int): Int = load  // => overrides tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel.tow
  }

  def ready(): Int = find("Bow").map(_.tow(1)).getOrElse(0) + pilot.tow(2)  // => call tug-kit:src/main/scala/harbor/tug/Fleet.scala::Fleet.find; call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; call tug-kit:src/main/scala/harbor/tug/Vessel.scala::Vessel.tow; field ::Harbor.pilot
  def pull(other: { def tow(load: Int): Int }): Int = other.tow(1)  // ??
}
