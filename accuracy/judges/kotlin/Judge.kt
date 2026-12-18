// The Kotlin judge: what the Kotlin compiler (K1 front end) says each name means. It parses and
// type-checks only. It never builds, never runs annotation processors or Gradle, and never runs
// the code it reads.
//
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent), for Kotlin files. A meaning is
// file::Name for code in the corpus (Kotlin or Java), "outside" for the standard library and the
// JDK, "value" for a local, and empty when the compiler does not know.
import org.jetbrains.kotlin.cli.common.config.addKotlinSourceRoot
import org.jetbrains.kotlin.cli.common.messages.MessageCollector
import org.jetbrains.kotlin.cli.jvm.compiler.EnvironmentConfigFiles
import org.jetbrains.kotlin.cli.jvm.compiler.KotlinCoreEnvironment
import org.jetbrains.kotlin.cli.jvm.compiler.NoScopeRecordCliBindingTrace
import org.jetbrains.kotlin.cli.jvm.compiler.TopDownAnalyzerFacadeForJVM
import org.jetbrains.kotlin.cli.jvm.config.addJavaSourceRoot
import org.jetbrains.kotlin.cli.jvm.config.addJvmClasspathRoots
import com.intellij.openapi.util.Disposer
import com.intellij.psi.PsiClass
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiMember
import com.intellij.psi.PsiMethod
import org.jetbrains.kotlin.config.*
import org.jetbrains.kotlin.descriptors.*
import org.jetbrains.kotlin.descriptors.impl.LocalVariableDescriptor
import org.jetbrains.kotlin.descriptors.impl.TypeAliasConstructorDescriptor
import org.jetbrains.kotlin.psi.*
import org.jetbrains.kotlin.resolve.BindingContext
import org.jetbrains.kotlin.resolve.DescriptorToSourceUtils
import org.jetbrains.kotlin.resolve.DescriptorUtils
import org.jetbrains.kotlin.types.error.ErrorUtils
import java.io.File
import java.io.PrintWriter

lateinit var corpus: File
lateinit var defs: PrintWriter
lateinit var refs: PrintWriter
lateinit var bases: PrintWriter
val counts = sortedMapOf<String, Int>()

// Source sets that are not for the JVM
val notJvm = Regex("^(js|native|apple|linux|mingw|wasm|ios|macos|tvos|watchos|android|nonJvm|nonApple|unix|posix|darwin|windows)", RegexOption.IGNORE_CASE)

// The `expect` declarations of shared code and the `actual` ones of each platform, by package and name
val sides = HashMap<String, MutableList<String>>()
// `actual typealias` of the JVM: the class it names, and the key of its declaration in `sides`
val aliases = HashMap<String, String>()
// A JDK class that is a shared class of the code on the JVM, and that class
val expectOf = HashMap<String, String>()

fun skipped(f: File): Boolean {
    val parts = f.relativeTo(corpus).invariantSeparatorsPath.split("/")
    if (parts.any { it == "buildSrc" || it == "build-logic" || it == "build" }) return true
    val src = parts.indexOf("src")
    return src >= 0 && src + 1 < parts.size - 1 && notJvm.containsMatchIn(parts[src + 1])
}

fun rel(path: String): String? {
    val f = File(path)
    return if (f.absolutePath.startsWith(corpus.absolutePath + "/")) f.relativeTo(corpus).invariantSeparatorsPath else null
}

/** The name of a declaration inside its file: the classes around it and its own name */
fun qual(e: PsiElement?): String? {
    if (e == null) return null
    val names = ArrayList<String>()
    var p: PsiElement? = e
    while (p != null && p !is KtFile && p !is com.intellij.psi.PsiFile) {
        when (p) {
            is KtObjectDeclaration -> {
                if (p.isObjectLiteral()) return null
                names.add(p.name ?: "Companion")
            }
            is KtClassOrObject -> names.add(p.name ?: return null)
            is KtNamedFunction -> if (p === e || p.parent is KtFile || p.parent is KtClassBody) names.add(p.name ?: return null) else return null
            is KtSecondaryConstructor -> names.add("constructor")
            is KtPrimaryConstructor -> {}
            is KtProperty -> if (p === e) names.add(p.name ?: return null)
            is KtParameter -> if (p === e) names.add(p.name ?: return null)
            is KtEnumEntry -> names.add(p.name ?: return null)
            is PsiMethod -> names.add(if (p.isConstructor) "constructor" else p.name)
            is PsiClass -> names.add(p.name ?: return null)
            is PsiMember -> names.add(p.name ?: return null)
            is KtFunctionLiteral, is KtNamedFunction -> return null
        }
        p = p.parent
    }
    return names.reversed().joinToString(".").ifEmpty { null }
}

class Lines(text: String) {
    private val starts = ArrayList<Int>().also { s -> s.add(0); text.forEachIndexed { i, c -> if (c == '\n') s.add(i + 1) } }
    fun line(offset: Int): Int { var i = starts.binarySearch(offset); if (i < 0) i = -i - 2; return i + 1 }
    fun col(offset: Int): Int = offset - starts[line(offset) - 1]
}

fun main(args: Array<String>) {
    corpus = File(args[0]).canonicalFile
    val out = File(args[1]); out.mkdirs()
    defs = PrintWriter(File(out, "defs.tsv")); refs = PrintWriter(File(out, "refs.tsv")); bases = PrintWriter(File(out, "bases.tsv"))
    val all = corpus.walkTopDown().filter { it.isFile && !skipped(it) }.toList()
    val kotlin = all.filter { it.name.endsWith(".kt") }
    val java = all.filter { it.name.endsWith(".java") && it.name != "module-info.java" }
    val disposable = Disposer.newDisposable()
    val conf = CompilerConfiguration()
    conf.put(CommonConfigurationKeys.MESSAGE_COLLECTOR_KEY, MessageCollector.NONE)
    conf.put(CommonConfigurationKeys.MODULE_NAME, "judge")
    conf.put(JVMConfigurationKeys.JDK_HOME, File(System.getProperty("java.home")))
    conf.languageVersionSettings = LanguageVersionSettingsImpl(
        LanguageVersion.KOTLIN_1_9, ApiVersion.KOTLIN_1_9,
        mapOf(), mapOf(LanguageFeature.MultiPlatformProjects to LanguageFeature.State.ENABLED),
    )
    kotlin.forEach { conf.addKotlinSourceRoot(it.path) }
    java.map { it.parentFile }.distinct().forEach { conf.addJavaSourceRoot(it) }
    conf.addJvmClasspathRoots(File("/opt/kotlinc/lib").listFiles()!!.filter { it.name.startsWith("kotlin-stdlib") || it.name == "annotations-13.0.jar" })
    val env = KotlinCoreEnvironment.createForProduction(disposable, conf, EnvironmentConfigFiles.JVM_CONFIG_FILES)
    val files = env.getSourceFiles()
    val trace = NoScopeRecordCliBindingTrace(env.project)
    val result = TopDownAnalyzerFacadeForJVM.analyzeFilesWithJavaIntegration(env.project, files, trace, conf, env::createPackagePartProvider)
    val bc = result.bindingContext
    System.err.println("${files.size} Kotlin files, ${java.size} Java files")
    // First the declarations, of all code. The code of other platforms is not checked, but its
    // declarations are listed, and those of its `actual` side are twins of the shared ones.
    for (file in files) {
        val path = rel(file.virtualFilePath) ?: continue
        Visitor(path, file, bc, true, false).also { file.accept(it) }
    }
    val factory = org.jetbrains.kotlin.psi.KtPsiFactory(env.project)
    val others = corpus.walkTopDown().filter { it.isFile && it.name.endsWith(".kt") && skipped(it) && !it.relativeTo(corpus).invariantSeparatorsPath.split("/").any { p -> p == "buildSrc" || p == "build-logic" || p == "build" } }.toList()
    for (f in others) {
        val path = f.relativeTo(corpus).invariantSeparatorsPath
        val file = factory.createFile(f.name, f.readText())
        Visitor(path, file, bc, false, false).also { file.accept(it) }
    }
    System.err.println("${others.size} files of other platforms, declarations only")
    // `actual typealias IOException = java.io.IOException`: on the JVM the shared `expect class
    // IOException` is the JDK's, and a use of either is a use of the code's declaration.
    for ((fq, key) in aliases) {
        val shared = sides[key]?.firstOrNull { it.contains("/commonMain/") } ?: sides[key]?.firstOrNull() ?: continue
        expectOf[fq] = shared
    }
    System.err.println("${expectOf.size} shared classes that are JDK classes on the JVM")
    // Then what each name means
    for (file in files) {
        val path = rel(file.virtualFilePath) ?: continue
        Visitor(path, file, bc, true, true).also { file.accept(it) }
    }
    defs.close(); refs.close(); bases.close()
    PrintWriter(File(out, "twins.tsv")).use { w ->
        for (group in sides.values) for (a in group) for (b in group) if (a != b) w.println("$a\t$b")
    }
    System.err.println(counts.entries.joinToString(", ") { "${it.key} ${it.value}" })
    Disposer.dispose(disposable)
}

class Visitor(val path: String, val file: KtFile, val bc: BindingContext, val checked: Boolean, val meanings: Boolean) : KtTreeVisitorVoid() {
    val lines = Lines(file.text)

    fun meaning(d: DeclarationDescriptor?): String {
        if (d == null || ErrorUtils.isError(d)) return ""
        if (d is LocalVariableDescriptor || d is ValueParameterDescriptor || d is TypeParameterDescriptor) return "value"
        if (d is PackageViewDescriptor || d is PackageFragmentDescriptor) return "package"
        var target: DeclarationDescriptor = d
        if (target is CallableMemberDescriptor) target = DescriptorUtils.unwrapFakeOverride(target)
        // `okio.IOException`, which is `actual typealias IOException = java.io.IOException` on the
        // JVM, names the shared `expect class IOException`.
        if (target is TypeAliasConstructorDescriptor) target = target.typeAliasDescriptor
        if (target is TypeAliasDescriptor) {
            val alias = DescriptorToSourceUtils.descriptorToDeclaration(target) as? KtTypeAlias
            if (alias != null && alias.hasModifier(org.jetbrains.kotlin.lexer.KtTokens.ACTUAL_KEYWORD)) {
                val shared = sides[alias.containingKtFile.packageFqName.asString() + "/" + alias.name + "/class"]
                val one = shared?.firstOrNull { it.contains("/commonMain/") } ?: shared?.firstOrNull()
                if (one != null) return one
            }
        }
        // A constructor stands for its class.
        if (target is ConstructorDescriptor) target = target.constructedClass
        if (target is PropertyAccessorDescriptor) target = target.correspondingProperty
        // A companion is part of its class: `Ship("x")` may call its `invoke`.
        if (target is ClassDescriptor && target.isCompanionObject) target = target.containingDeclaration
        val psi = DescriptorToSourceUtils.descriptorToDeclaration(target) ?: return outside(target)
        val f = psi.containingFile?.virtualFile?.path ?: return "outside"
        val r = rel(f) ?: return "outside"
        val q = qual(psi) ?: return ""
        return "$r::$q"
    }

    /** "outside", or also the shared class of the code that a JDK class is on the JVM */
    fun outside(target: DeclarationDescriptor): String {
        val owner = if (target is ClassDescriptor) target else target.containingDeclaration as? ClassDescriptor ?: return "outside"
        val shared = expectOf[DescriptorUtils.getFqNameSafe(owner).asString()] ?: return "outside"
        return if (owner === target) "outside|~$shared" else "outside|~$shared.${target.name.asString()}"
    }

    /** The outermost named function around a place, by the names that defs.tsv uses */
    fun outermost(e: PsiElement): String {
        var found = ""
        var p: PsiElement? = e.parent
        while (p != null && p !is KtFile) {
            if (p is KtNamedFunction && p.name != null && (p.parent is KtFile || p.parent is KtClassBody)) qual(p)?.let { found = it }
            if (p is KtSecondaryConstructor) qual(p)?.let { found = it }
            p = p.parent
        }
        return found
    }

    fun use(e: PsiElement, name: String, kind: String, d: DeclarationDescriptor?) {
        write(e, name, kind, meaning(d))
    }

    fun write(e: PsiElement, name: String, kind: String, m: String) {
        if (!checked || !meanings) return
        if (m == "package") return
        val key = kind + " " + (if (m.contains("::")) "code" else m.ifEmpty { "unknown" })
        counts[key] = (counts[key] ?: 0) + 1
        val at = e.textRange.startOffset
        refs.println("$path\t${lines.line(at)}\t${lines.col(at)}\t$name\t$kind\t${outermost(e)}\t$m")
    }

    fun define(e: KtNamedDeclaration, kind: String) {
        if (meanings) return
        val q = qual(e) ?: return
        var p: com.intellij.psi.PsiElement? = e
        var side = false
        while (p != null && p !is KtFile) {
            if (p is KtModifierListOwner && (p.hasModifier(org.jetbrains.kotlin.lexer.KtTokens.EXPECT_KEYWORD) || p.hasModifier(org.jetbrains.kotlin.lexer.KtTokens.ACTUAL_KEYWORD))) side = true
            p = p.parent
        }
        if (side) sides.getOrPut(file.packageFqName.asString() + "/" + q + "/" + kind) { ArrayList() }.add("$path::$q")
        val at = (e.nameIdentifier ?: e).textRange.startOffset
        defs.println("$path\t$q\t$kind\t${lines.line(at)}\t${lines.line(e.textRange.startOffset)}\t${lines.line(e.textRange.endOffset - 1)}")
    }

    override fun visitClassOrObject(c: KtClassOrObject) {
        if (!meanings && !(c is KtObjectDeclaration && c.isObjectLiteral())) {
            if (c.nameIdentifier != null) define(c, "class")
            else qual(c)?.let { q ->
                val at = c.textRange.startOffset
                defs.println("$path\t$q\tclass\t${lines.line(at)}\t${lines.line(at)}\t${lines.line(c.textRange.endOffset - 1)}")
            }
            val me = qual(c)
            if (me != null && checked) for (entry in c.superTypeListEntries) {
                val ref = (entry.typeReference?.typeElement as? KtUserType)?.referenceExpression ?: continue
                val m = meaning(bc[BindingContext.REFERENCE_TARGET, ref])
                val code = m.split("|").firstOrNull { it.contains("::") }
                if (code != null) bases.println("$path::$me\t$code")
            }
        }
        super.visitClassOrObject(c)
    }

    override fun visitNamedFunction(f: KtNamedFunction) {
        if (f.parent is KtFile || f.parent is KtClassBody) define(f, "function")
        super.visitNamedFunction(f)
    }

    override fun visitSecondaryConstructor(c: KtSecondaryConstructor) {
        val q = qual(c)
        if (q != null && !meanings) {
            val at = (c.getConstructorKeyword()).textRange.startOffset
            defs.println("$path\t$q\tfunction\t${lines.line(at)}\t${lines.line(c.textRange.startOffset)}\t${lines.line(c.textRange.endOffset - 1)}")
        }
        super.visitSecondaryConstructor(c)
    }

    override fun visitProperty(p: KtProperty) {
        if (!p.isLocal) define(p, "field")
        super.visitProperty(p)
    }

    override fun visitParameter(p: KtParameter) {
        if (p.hasValOrVar() && p.parent?.parent is KtPrimaryConstructor) define(p, "field")
        super.visitParameter(p)
    }

    override fun visitEnumEntry(e: KtEnumEntry) {
        define(e, "member")
        super.visitEnumEntry(e)
    }

    override fun visitPackageDirective(d: KtPackageDirective) {}

    override fun visitTypeAlias(t: KtTypeAlias) {
        if (!meanings && checked && t.hasModifier(org.jetbrains.kotlin.lexer.KtTokens.ACTUAL_KEYWORD)) {
            val expanded = bc[BindingContext.TYPE_ALIAS, t]?.expandedType?.constructor?.declarationDescriptor
            if (expanded != null) aliases[DescriptorUtils.getFqNameSafe(expanded).asString()] = file.packageFqName.asString() + "/" + t.name + "/class"
        }
        super.visitTypeAlias(t)
    }

    override fun visitImportDirective(d: KtImportDirective) {
        if (d.isAllUnder) return
        val ref = d.importedReference
        val last = when (ref) {
            is KtDotQualifiedExpression -> ref.selectorExpression as? KtSimpleNameExpression
            is KtSimpleNameExpression -> ref
            else -> null
        } ?: return
        val one = bc[BindingContext.REFERENCE_TARGET, last]
        // An import of a name imports every function of that name: each is right.
        val all = (listOfNotNull(one) + (bc[BindingContext.AMBIGUOUS_REFERENCE_TARGET, last] ?: emptyList())).filter { it !is PackageViewDescriptor }
        if (all.isEmpty()) return
        val said = all.map { meaning(it) }.distinct()
        val m = if (said.any { it.contains("::") }) said.flatMap { it.split("|") }.filter { it.contains("::") }.distinct().joinToString("|") else said.first()
        write(last, last.getReferencedName(), "import", m)
    }

    override fun visitSimpleNameExpression(e: KtSimpleNameExpression) {
        if (e is KtOperationReferenceExpression || e is KtLabelReferenceExpression) return
        val name = e.getReferencedName()
        if (name == "this" || name == "super") return
        val d = bc[BindingContext.REFERENCE_TARGET, e] ?: bc[BindingContext.AMBIGUOUS_REFERENCE_TARGET, e]?.singleOrNull()
        val parent = e.parent
        val kind = when {
            parent is KtUserType -> "type"
            parent is KtCallExpression && parent.calleeExpression === e -> if (d is ConstructorDescriptor) "new" else "call"
            parent is KtConstructorCalleeExpression || parent is KtUserType && parent.parent?.parent is KtConstructorCalleeExpression -> "new"
            d is ClassDescriptor -> "type"
            else -> "ref"
        }
        use(e, name, kind, d)
        super.visitSimpleNameExpression(e)
    }
}
