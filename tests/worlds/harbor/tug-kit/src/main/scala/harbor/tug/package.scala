package harbor

package object tug {
  type Towline[+T] = Line  // => ref src/main/scala/harbor/tug/Line.scala::Line
  val spareLine: Line = Line(5)  // => call src/main/scala/harbor/tug/Line.scala::Line; call src/main/scala/harbor/tug/Line.scala::Line.constructor; ref src/main/scala/harbor/tug/Line.scala::Line
}
