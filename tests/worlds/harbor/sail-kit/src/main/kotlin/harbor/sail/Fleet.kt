package harbor.sail

// It adds to Kotlin's own `Iterable`, which this code does not define.
fun <T> Iterable<T>.tally(): Int = fold(0) { n, _ -> n + 1 }

/** The sails that one ship carries. */
class Fleet(private val sails: List<Sail>) : Iterable<Sail> {  // => ref src/main/kotlin/harbor/sail/Sail.kt::Sail
    override fun iterator(): Iterator<Sail> = sails.iterator()  // => field ::Fleet.sails; ref src/main/kotlin/harbor/sail/Sail.kt::Sail

    fun size(): Int = tally()  // => call ::tally
}
