package harbor.sail

interface Mast {
    fun height(): Int
}

class Pole(private val metres: Int) : Mast {  // => inherits ::Mast
    override fun height(): Int = metres  // => field ::Pole.metres; overrides ::Mast.height
}

data class Rig(val sail: Sail, val mast: Mast)  // => ref ::Mast; ref src/main/kotlin/harbor/sail/Sail.kt::Sail

enum class Wind {
    CALM,
    GALE;

    fun strong(): Boolean = this == GALE  // => field ::Wind.GALE
}

object Riggers {
    fun all(): List<Sail> = listOf(Sail.of("main"))  // => call src/main/kotlin/harbor/sail/Sail.kt::Sail.of; ref src/main/kotlin/harbor/sail/Sail.kt::Sail
}

fun Sail.rig(mast: Mast): Rig = Rig(this, mast)  // => call ::Rig; call ::Rig.constructor; ref ::Mast; ref ::Rig; ref src/main/kotlin/harbor/sail/Sail.kt::Sail

fun Mast.rig(): Rig = Rig(Sail.of("jib"), this)  // => call ::Rig; call ::Rig.constructor; call src/main/kotlin/harbor/sail/Sail.kt::Sail.of; ref ::Mast; ref ::Rig

fun weather(): Wind = Wind.CALM  // => field ::Wind.CALM; ref ::Wind
