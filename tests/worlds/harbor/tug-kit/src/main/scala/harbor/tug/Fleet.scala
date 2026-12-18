package harbor.tug

import scala.collection.mutable
import harbor.tug.rich._  // => import src/main/scala/harbor/tug/rich.scala::rich

object Fleet {
  val flagship: Tug = Tug.of("Bollard", 8)  // => call src/main/scala/harbor/tug/Tug.scala::Tug.of; ref src/main/scala/harbor/tug/Tug.scala::Tug
  private val moored = mutable.Map[String, Tug]()  // => ref src/main/scala/harbor/tug/Tug.scala::Tug

  def add(tug: Tug): Unit = moored.put(tug.name, tug)  // => field ::Fleet.moored; field src/main/scala/harbor/tug/Tug.scala::Tug.name; ref src/main/scala/harbor/tug/Tug.scala::Tug
  def find(name: String): Option[Tug] = moored.get(name)  // => field ::Fleet.moored; ref src/main/scala/harbor/tug/Tug.scala::Tug
  def tide(): Tide = Tide.Low  // => field src/main/scala/harbor/tug/Line.scala::Tide.Low; ref src/main/scala/harbor/tug/Line.scala::Tide
  def strength(): Int = flagship.doubled(4)  // => call src/main/scala/harbor/tug/rich.scala::rich.Towing.doubled; field ::Fleet.flagship
}
