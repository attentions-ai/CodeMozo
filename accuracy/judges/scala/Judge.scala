// The Scala judge: what the Scala 2.13 compiler says each name means. It parses and type-checks
// only. It stops after the typer, expands no macros, loads no compiler plugins, never runs sbt or
// Mill, and never runs the code it reads.
//
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent), for the Scala files. A meaning is
// file::Name for code in the corpus (Scala or Java), "outside" for the Scala library and the JDK,
// "value" for a local, and empty when the compiler does not know.
//
// The compiler sees the code of the corpus, the Scala library and the JDK, and nothing else: a name
// that comes from another library stays unknown. One file that the compiler cannot parse or name
// stops the typer for all the others, so such a file is left out, with its reason on standard error.
import java.io.{File, PrintWriter}
import scala.collection.mutable
import scala.reflect.internal.util.{BatchSourceFile, SourceFile}
import scala.reflect.io.AbstractFile
import scala.tools.nsc.{Global, Settings}
import scala.tools.nsc.reporters.StoreReporter

object Judge {
  @volatile var failed = false

  def main(args: Array[String]): Unit = {
    // The compiler goes deep into long expressions: it gets a large stack.
    val work: Runnable = () => try run(args) catch { case e: Throwable => e.printStackTrace(); failed = true }
    val t = new Thread(null, work, "judge", 1L << 29)
    t.start()
    t.join()
    if (failed) sys.exit(1)
  }

  /** Folders of other Scala versions or platforms, as Mill and sbt name them: src-3, src-2.12, src-js */
  def kept(dir: String): Boolean = {
    val m = """^(src|templates|scala)-(.+)$""".r.findFirstMatchIn(dir)
    m.forall { m =>
      val tags = m.group(2).split('-').toList
      val platforms = tags.filter(Set("jvm", "js", "native", "wasm"))
      val versions = tags.filterNot(Set("jvm", "js", "native", "wasm"))
      versions.forall(Set("2", "2.13", "2.11+", "2.12+", "2.13+")) && (platforms.isEmpty || platforms.contains("jvm"))
    }
  }

  /** Build code, as sbt's `project` folder, and code of other versions and platforms */
  def skipped(rel: String): Boolean = {
    val parts = rel.split('/').toList
    val dirs = parts.init
    dirs.exists(d => !kept(d) || d == "out" || d == "target" || d.startsWith(".")) || parts.lift(1).contains("project")
  }

  def walk(f: File): List[File] =
    if (f.isDirectory) Option(f.listFiles).toList.flatten.sortBy(_.getName).flatMap(walk) else List(f)

  def run(args: Array[String]): Unit = {
    val corpus = new File(args(0)).getCanonicalFile
    val out = new File(args(1))
    out.mkdirs()
    val prefix = corpus.getPath + "/"
    val all = walk(corpus).filter { f =>
      val n = f.getName
      (n.endsWith(".scala") || n.endsWith(".java")) && n != "module-info.java" && !skipped(f.getPath.stripPrefix(prefix))
    }
    System.err.println(s"${all.count(_.getName.endsWith(".scala"))} Scala files, ${all.count(_.getName.endsWith(".java"))} Java files")
    val libs = Seq("scala-library", "scala-reflect").map(n => s"/opt/scala/$n.jar").mkString(":")
    var files = all
    var done = false
    var round = 0
    while (!done) {
      round += 1
      val settings = new Settings(msg => System.err.println(msg))
      val (ok, _) = settings.processArguments(
        List("-Ystop-after:typer", "-Ymacro-expand:none", "-Yrangepos", "-Xsource:3", "-nowarn", "-classpath", libs),
        processAll = true,
      )
      if (!ok) sys.error("the compiler did not take its settings")
      val reporter = new StoreReporter(settings)
      val global = new Global(settings, reporter)
      val run = new global.Run
      run.compileSources(files.map(f => new BatchSourceFile(AbstractFile.getFile(f))))
      val units = run.units.toList
      // The typer runs on every file or on none: the compiler goes past it, or stops before it.
      val typed = global.globalPhase.id > run.typerPhase.id
      System.err.println(s"round $round: the compiler stopped at ${global.globalPhase.name}")
      if (typed) {
        val errors = reporter.infos.count(_.severity.toString == "ERROR")
        System.err.println(s"round $round: ${units.size} files typed, $errors errors of the compiler")
        val defs = new PrintWriter(new File(out, "defs.tsv"))
        val refs = new PrintWriter(new File(out, "refs.tsv"))
        val bases = new PrintWriter(new File(out, "bases.tsv"))
        val walk = new Walk(global, prefix, defs, refs, bases)
        for (u <- units) walk.unit(u.asInstanceOf[walk.g.CompilationUnit])
        defs.close(); refs.close(); bases.close()
        System.err.println(walk.counts.map { case (k, n) => s"$k $n" }.mkString(", "))
        if (walk.broken > 0) System.err.println(s"${walk.broken} files could not be walked whole")
        done = true
      } else {
        // The typer did not run: leave out the files with errors, and try again.
        val bad = reporter.infos.toList.filter(i => i.severity.toString == "ERROR" && i.pos.isDefined)
        val paths = bad.map(_.pos.source.file.path).toSet
        if (paths.isEmpty) {
          reporter.infos.foreach(i => System.err.println(s"${i.pos}: ${i.msg}"))
          sys.error("the typer did not run, and no file is to blame")
        }
        for (i <- bad.groupBy(_.pos.source.file.path).values.map(_.head))
          System.err.println(s"left out ${i.pos.source.file.path.stripPrefix(prefix)}:${i.pos.line}: ${i.msg.linesIterator.next()}")
        files = files.filterNot(f => paths(f.getPath))
      }
    }
  }
}

class Walk(val g: Global, prefix: String, defs: PrintWriter, refs: PrintWriter, bases: PrintWriter) {
  import g._

  val counts = mutable.TreeMap[String, Int]()
  val defined = mutable.Set[(String, String, Int)]()
  var broken = 0

  def rel(path: String): Option[String] = if (path.startsWith(prefix)) Some(path.stripPrefix(prefix)) else None

  def fileOf(s: Symbol): Option[String] = if (s.pos.isDefined) rel(s.pos.source.file.path) else None

  /** The name of a definition inside its file: the classes, objects and functions around it */
  def qual(s0: Symbol): Option[String] = {
    val parts = mutable.ListBuffer[String]()
    var s = if (s0.isModule) s0.moduleClass else s0
    while (s != NoSymbol && !s.hasPackageFlag) {
      if (s.isAnonymousClass || s.isAnonymousFunction || s.name.decoded.startsWith("<refinement")) return None
      // The members of a package object are the package's.
      if (s.isPackageObjectClass || s.isLocalDummy) ()
      else if (s.isConstructor) parts += "constructor"
      else if (s.isSetter) parts += s.name.decoded.trim.stripSuffix("_=")
      else parts += s.name.decoded.trim
      s = s.owner
    }
    if (parts.isEmpty) None else Some(parts.reverse.mkString("."))
  }

  def meaning(s0: Symbol): String = {
    if (s0 == null || s0 == NoSymbol || s0.isError) return ""
    var s = s0
    if (s.hasPackageFlag) return "package"
    if (s.isParameter || s.isTypeParameterOrSkolem || s.isExistential) return "value"
    // A getter or a setter stands for its field, a constructor for its class, and an object for
    // the class of the object, which has the same name as its companion class.
    if (s.isSetter) s = s.getterIn(s.owner) orElse s
    if (s.isGetter) s = (try s.accessed catch { case _: Throwable => NoSymbol }) orElse s
    if (s.isConstructor) s = s.owner
    // `Line(5)` makes a Line, through the `apply` that the compiler writes for a case class.
    if (s.isCaseApplyOrUnapply && s.name == nme.apply) s = s.owner.companionClass orElse s
    if (s.isModule) s = s.moduleClass
    if (s.isTerm && !s.isMethod && s.isLocalToBlock) return "value"
    fileOf(s) match {
      case None => "outside"
      case Some(f) => qual(s).map(q => s"$f::$q").getOrElse("")
    }
  }

  def unit(u: CompilationUnit): Unit = {
    val file = rel(u.source.file.path).getOrElse(return)
    try new V(u.source, file).visit(u.body, "", false)
    catch { case e: Throwable => broken += 1; System.err.println(s"$file: ${e.getClass.getSimpleName}: ${e.getMessage}") }
  }

  class V(src: SourceFile, file: String) {
    val text = src.content

    def line(at: Int): Int = src.offsetToLine(at) + 1

    /** Where a tree's name is, or -1 when the compiler gave it no place */
    def point(t: Tree): Int = if (t != null && t.pos.isDefined) t.pos.point else -1

    /** The name written at a place of the code: an identifier, an operator, or a name in backquotes */
    def written(at: Int): String = {
      if (at < 0 || at >= text.length) return ""
      if (text(at) == '`') {
        val end = text.indexOf('`', at + 1)
        return if (end > at) new String(text, at + 1, end - at - 1) else ""
      }
      val ident = Character.isJavaIdentifierStart(text(at))
      var end = at
      def part(c: Char) = if (ident) Character.isJavaIdentifierPart(c) else "+-*/%<>=!&|^~?:\\@#".indexOf(c) >= 0
      while (end < text.length && part(text(end))) end += 1
      new String(text, at, end - at)
    }

    def use(at: Int, name: String, kind: String, outer: String, s: Symbol): Unit = {
      // The name of a definition, where it is defined, is no use of it.
      if (s.pos.isDefined && s.pos.source.file.path == src.file.path && s.pos.point == at) return
      write(at, name, kind, outer, meaning(s))
    }

    // score.py splits meanings on `|`, so a method named `|` or `||` cannot be written. It is left out.
    def write(at: Int, name: String, kind: String, outer: String, m: String): Unit = {
      if (at < 0 || m == "package" || name.isEmpty || name == "_" || name.startsWith("<") || name.contains("$")) return
      if (name.contains("|") || m.split("[|]").exists(_.endsWith("."))) return
      val key = kind + " " + (if (m.contains("::")) "code" else if (m.isEmpty) "unknown" else m)
      counts(key) = counts.getOrElse(key, 0) + 1
      val ln = line(at)
      refs.println(s"$file\t$ln\t${at - src.lineToOffset(ln - 1)}\t$name\t$kind\t$outer\t$m")
    }

    def define(t: Tree, s: Symbol, kind: String): Unit = {
      val q = qual(s) match { case Some(q) => q; case None => return }
      if (q.contains("|")) return
      if (!t.pos.isDefined) return
      val at = line(t.pos.point)
      if (!defined.add((file, q, at))) return
      val start = if (t.pos.isRange) line(t.pos.start) else at
      val end = if (t.pos.isRange) line(math.max(t.pos.start, t.pos.end - 1)) else at
      defs.println(s"$file\t$q\t$kind\t$at\t$start\t$end")
    }

    /** The parents that a class writes after `extends`. Its type may not be known whole. */
    def parents(s: Symbol, impl: Template): Unit = {
      val me = meaning(s)
      if (!me.contains("::")) return
      for (p <- impl.parents if p.tpe != null) {
        val m = meaning(p.tpe.typeSymbol)
        if (m.contains("::") && m != me) bases.println(s"$me\t$m")
      }
    }

    /** Whether the code writes this definition, and the compiler did not add it */
    def written(t: Tree, s: Symbol): Boolean = s != null && s != NoSymbol && !s.isSynthetic && t.pos.isOpaqueRange

    /** Where the name of a type is written, as `Ship` of `new a.Ship[T](x)` */
    def typePoint(t: Tree): Int = t match {
      case tt: TypeTree if tt.original != null => typePoint(tt.original)
      case AppliedTypeTree(tpt, _) => typePoint(tpt)
      case _ => point(t)
    }

    def visit(t: Tree, outer: String, callee: Boolean): Unit = t match {
      case null | EmptyTree => ()
      case PackageDef(_, stats) => stats.foreach(visit(_, outer, false))
      case cd @ ClassDef(_, _, tparams, impl) =>
        if (written(cd, cd.symbol) && !cd.symbol.isAnonymousClass) { define(cd, cd.symbol, "class"); parents(cd.symbol, impl) }
        tparams.foreach(visit(_, outer, false))
        template(impl, outer)
      case md @ ModuleDef(_, _, impl) =>
        if (written(md, md.symbol)) { define(md, md.symbol, "class"); parents(md.symbol.moduleClass, impl) }
        template(impl, outer)
      case dd @ DefDef(_, _, tparams, vparamss, tpt, rhs) =>
        val s = dd.symbol
        if (s == null || s == NoSymbol) { visit(rhs, outer, false); return }
        // What the compiler writes, as the methods of a case class, has no uses of its own.
        if (s.isSynthetic || s.isSetter) return
        if (s.isPrimaryConstructor) { visit(rhs, outer, false); return }
        if (s.isGetter) {
          // A getter of a field only reads it. A `val` of a trait has no field, and is its own.
          if (!s.owner.isTrait) return
          locally {
            if (written(dd, s) && s.owner.isClass) define(dd, s, "field")
            visit(tpt, outer, false)
            visit(rhs, outer, false)
          }
          return
        }
        var inner = outer
        if (written(dd, s) && s.owner.isClass) {
          define(dd, s, "function")
          if (outer.isEmpty) inner = qual(s).getOrElse("")
        }
        tparams.foreach(visit(_, inner, false))
        vparamss.flatten.foreach(p => { visit(p.tpt, inner, false); visit(p.rhs, inner, false) })
        visit(tpt, inner, false)
        visit(rhs, inner, false)
      case vd @ ValDef(_, _, tpt, rhs) =>
        val s = vd.symbol
        if (s != null && s != NoSymbol && s.isSynthetic) return
        if (written(vd, s) && s.owner.isClass && !s.isParameter) define(vd, s, "field")
        visit(tpt, outer, false)
        visit(rhs, outer, false)
      case td @ TypeDef(_, _, tparams, rhs) =>
        val s = td.symbol
        if (written(td, s) && s.owner.isClass && !s.isParameter) define(td, s, "type")
        tparams.foreach(visit(_, outer, false))
        visit(rhs, outer, false)
      case Import(expr, selectors) => imports(expr, selectors, outer)
      case Apply(fun, args) =>
        visit(fun, outer, true)
        args.foreach(visit(_, outer, false))
      case TypeApply(fun, targs) =>
        visit(fun, outer, callee)
        targs.foreach(visit(_, outer, false))
      case sel @ Select(qual, _) =>
        select(sel, outer, callee)
      case id @ Ident(_) => name(id, point(id), outer, callee)
      case tt: TypeTree => if (tt.original != null) visit(tt.original, outer, false)
      case Annotated(_, arg) => visit(arg, outer, false)
      case This(_) | Super(_, _) => ()
      case _ => t.children.foreach(visit(_, outer, false))
    }

    def template(impl: Template, outer: String): Unit = {
      impl.parents.foreach(visit(_, outer, false))
      visit(impl.self.tpt, outer, false)
      impl.body.foreach(visit(_, outer, false))
    }

    def select(sel: Select, outer: String, callee: Boolean): Unit = {
      val s = sel.symbol
      sel.qualifier match {
        // `new Ship(x)` makes a Ship.
        case New(tpt) if s != null && s != NoSymbol && s.owner.isAnonymousClass => return
        case New(tpt) =>
          val at = typePoint(tpt)
          if (s != null && s != NoSymbol) use(at, written(at), "new", outer, s)
          else write(at, written(at), "new", outer, "")
          return
        // `extends Hull(x)` calls the constructor of the parent. `this(x)` calls another one.
        case Super(_, _) | This(_) if s != null && s.isConstructor =>
          val at = point(sel)
          if (written(at) == s.owner.name.decoded) use(at, written(at), "new", outer, s)
          return
        case _ =>
      }
      // `Ship(x)` calls the `apply` of the object Ship.
      if (s != null && s != NoSymbol && s.name == nme.apply && sel.qualifier.symbol != null && sel.qualifier.symbol.isModule) {
        val at = point(sel)
        if (written(at) != "apply") {
          val kind = if (s.isCaseApplyOrUnapply) "new" else "call"
          use(at, written(at), kind, outer, s)
          visit(sel.qualifier, outer, false)
          return
        }
      }
      name(sel, point(sel), outer, callee)
      visit(sel.qualifier, outer, false)
    }

    /** A use of the name of a Select or an Ident, when the code writes it there */
    def name(t: Tree, at: Int, outer: String, callee: Boolean): Unit = {
      val s = t.symbol
      val known = s != null && s != NoSymbol && !s.isError
      val shown = if (known && s.isSetter) s.name.decoded.trim.stripSuffix("_=") else t.asInstanceOf[RefTree].name.decoded.trim
      if (!t.pos.isDefined || written(at) != shown) return
      if (known && s.hasPackageFlag) return
      val kind =
        if (t.isType || known && (s.isType || s.isModule)) "type"
        else if (!known) (if (callee) "call" else "ref")
        else if (s.isSetter || s.isGetter) "ref"
        else if (callee || s.isMethod) "call"
        else "ref"
      if (known) use(at, shown, kind, outer, s) else write(at, shown, kind, outer, "")
    }

    /** `import a.b.Ship`, `import a.b.{Ship, Berth => B}`, and `import a.Fleet._`, which imports
      * the members of the object Fleet */
    def imports(expr: Tree, selectors: List[ImportSelector], outer: String): Unit = {
      val from = expr.symbol
      for (sel <- selectors) {
        if (sel.isWildcard) {
          if (from != null && from != NoSymbol && !from.hasPackageFlag) {
            val at = point(expr)
            use(at, written(at), "import", outer, from)
          }
        } else if (sel.rename != nme.WILDCARD) {
          val found =
            if (expr.tpe == null) Nil
            else (expr.tpe.member(sel.name.toTermName).alternatives ++ expr.tpe.member(sel.name.toTypeName).alternatives).filter(_ != NoSymbol)
          val said = found.map(meaning).distinct
          if (!said.contains("package")) {
            // An import of a name imports every definition of that name: each is right.
            val code = said.flatMap(_.split('|')).filter(_.contains("::")).distinct
            val m = if (code.nonEmpty) code.mkString("|") else said.headOption.getOrElse("")
            write(sel.namePos, sel.name.decoded, "import", outer, m)
          }
        }
      }
    }
  }
}
