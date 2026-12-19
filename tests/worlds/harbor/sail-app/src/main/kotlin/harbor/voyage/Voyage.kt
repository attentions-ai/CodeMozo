package harbor.voyage

import harbor.sail.Fleet  // => import sail-kit:src/main/kotlin/harbor/sail/Fleet.kt::Fleet
import harbor.sail.Knots  // => import sail-kit:src/main/java/harbor/sail/Knots.java::Knots
import harbor.sail.Mast  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Mast
import harbor.sail.Pole  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Pole
import harbor.sail.Riggers  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Riggers
import harbor.sail.Sail  // => import sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail
import harbor.sail.Sail.Companion.toSail  // => import sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.toSail
import harbor.sail.Wind as Breeze  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Wind
import harbor.sail.rig  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::rig
import harbor.sail.stay  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::stay
import harbor.sail.tally  // => import sail-kit:src/main/kotlin/harbor/sail/Fleet.kt::tally
import harbor.sail.weather  // => import sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::weather

class Voyage(private val crew: Int) {
    private val main = Sail.of("main")  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.of
    private var spare = Sail.Builder().name("spare").area(4).build()  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.Builder; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.Builder.area; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.Builder.build; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.Builder.name

    fun sail(mast: Mast) {  // => ref sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Mast
        val main = main.hoist().trim(2)  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.trim; field ::Voyage.main
        main.reef(1, true).name.length  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.reef; field sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.name
        spare.rig(mast).sail.hoist()  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::rig; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; field ::Voyage.spare; field sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Rig.sail
        mast.rig().mast.height()  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Mast.height; call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::rig; field sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Rig.mast
        mast.stay.sail.hoist()  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; field sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Rig.sail; ref sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::stay
        spare.stay(mast).mast.height()  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Mast.height; call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::stay; field ::Voyage.spare; field sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Rig.mast
        Fleet(listOf(main, spare)).tally()  // => call sail-kit:src/main/kotlin/harbor/sail/Fleet.kt::Fleet; call sail-kit:src/main/kotlin/harbor/sail/Fleet.kt::Fleet.constructor; call sail-kit:src/main/kotlin/harbor/sail/Fleet.kt::tally; field ::Voyage.spare
        "jib".toSail().size  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.toSail; field sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.size
        Riggers.all().forEach { it.hoist() }  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Riggers.all; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist
        Riggers.all().map { s -> s.reef(crew) }  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Riggers.all; call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.reef; field ::Voyage.crew
        spare.let { it.trim(1) }  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.trim; field ::Voyage.spare
        with(main) { reef(3) }  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.reef
        spare.apply { hoist() }  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; field ::Voyage.spare
        Knots.tie(main.name)  // => call sail-kit:src/main/java/harbor/sail/Knots.java::Knots.tie; field sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.name
        if (weather() == Breeze.GALE || weather().strong()) {  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Wind.strong; call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::weather; field sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Wind.GALE; ref sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Wind
            stay()  // => call ::Voyage.stay
        }
    }

    fun check(any: Any) {
        if (any is Pole) {  // => ref sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Pole
            any.height()  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Pole.height
        }
        when (any) {
            is Sail -> any.hoist()  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.hoist; ref sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail
            is Mast -> any.rig()  // => call sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::rig; ref sail-kit:src/main/kotlin/harbor/sail/Rigging.kt::Mast
        }
    }

    private fun stay(): Int = crew  // => field ::Voyage.crew
}
