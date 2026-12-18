package harbor.tug

trait Vessel {
  def tow(load: Int): Int
  def size: Int = 1
  def moor(): String = "moored"
}

abstract class Hull(val length: Int) extends Vessel {  // => inherits ::Vessel
  override def size: Int = length / 2  // => field ::Hull.length; overrides ::Vessel.size
}
