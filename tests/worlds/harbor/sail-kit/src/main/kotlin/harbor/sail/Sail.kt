package harbor.sail

class Sail(val name: String, private val area: Int) {
    var hoisted: Boolean = false

    val size: Int
        get() = area * 2  // => field ::Sail.area

    fun hoist(): Sail = apply { hoisted = true }  // => field ::Sail.hoisted; ref ::Sail

    fun trim(by: Int) = apply { reef(by) }  // => call ::Sail.reef

    fun reef(by: Int): Sail = this  // => ref ::Sail

    fun reef(by: Int, slow: Boolean): Sail = this  // => ref ::Sail

    companion object {
        fun of(name: String): Sail = Sail(name, 10)  // => call ::Sail; call ::Sail.constructor; ref ::Sail

        fun String.toSail(): Sail = Sail(this, 1)  // => call ::Sail; call ::Sail.constructor; ref ::Sail
    }

    class Builder {
        private var name = ""
        private var area = 0

        fun name(name: String) = apply { this.name = name }  // => field ::Sail.Builder.name

        fun area(area: Int): Builder {  // => ref ::Sail.Builder
            this.area = area  // => field ::Sail.Builder.area
            return this
        }

        fun build(): Sail = Sail(name, area)  // => call ::Sail; call ::Sail.constructor; field ::Sail.Builder.area; field ::Sail.Builder.name; ref ::Sail
    }
}
