package harbor.sail

object Reefs {
    private fun String.lines(from: Int): List<String> = listOf(substring(from))
}

fun Sail.rigged(): Rig = rig(Pole(2))  // => call src/main/kotlin/harbor/sail/Rigging.kt::Pole; call src/main/kotlin/harbor/sail/Rigging.kt::Pole.constructor; call src/main/kotlin/harbor/sail/Rigging.kt::rig; ref src/main/kotlin/harbor/sail/Rigging.kt::Rig; ref src/main/kotlin/harbor/sail/Sail.kt::Sail
