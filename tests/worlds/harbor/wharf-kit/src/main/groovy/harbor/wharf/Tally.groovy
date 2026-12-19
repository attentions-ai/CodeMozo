package harbor.wharf

class Tally {
    static int count(List<Crate> crates) {  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate
        crates.count { it.heavy() }  // => call src/main/groovy/harbor/wharf/Crate.groovy::Crate.heavy
    }

    static String tag(Crate crate) {  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate
        "${crate.name}:${crate.kilos}"  // => field src/main/groovy/harbor/wharf/Crate.groovy::Crate.kilos; field src/main/groovy/harbor/wharf/Crate.groovy::Crate.name
    }
}

enum Tide {
    HIGH, LOW

    boolean rising() {
        this == HIGH  // => field ::Tide.HIGH
    }
}
