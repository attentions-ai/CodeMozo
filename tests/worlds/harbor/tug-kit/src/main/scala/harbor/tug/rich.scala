package harbor.tug

object rich {
  implicit class Towing(val tug: Tug) extends AnyVal {  // => ref src/main/scala/harbor/tug/Tug.scala::Tug
    def doubled(n: Int): Int = tug.tow(n) * 2  // => call src/main/scala/harbor/tug/Tug.scala::Tug.tow; field ::rich.Towing.tug
  }

  def slack(n: Int): Int = n - 1
}
