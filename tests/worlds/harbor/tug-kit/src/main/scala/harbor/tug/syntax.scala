package harbor.tug

extension (tug: Tug)  // => ref src/main/scala/harbor/tug/Tug.scala::Tug
  def berth(at: Int): String = tug.name + at  // => field src/main/scala/harbor/tug/Tug.scala::Tug.name

def launch(name: String): Tug = Tug.of(name)  // => call src/main/scala/harbor/tug/Tug.scala::Tug.of; ref src/main/scala/harbor/tug/Tug.scala::Tug
