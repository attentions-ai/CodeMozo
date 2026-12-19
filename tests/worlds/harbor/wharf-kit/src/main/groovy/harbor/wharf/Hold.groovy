package harbor.wharf

abstract class Hold implements Weighed {  // => inherits src/main/groovy/harbor/wharf/Weighed.groovy::Weighed
    protected List<Crate> crates = []  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate

    abstract int room()

    void stow(Crate crate) {  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate
        if (crates.size() < room()) {  // => call ::Hold.room; field ::Hold.crates
            crates.add(crate)  // => field ::Hold.crates
        }
    }

    int weight() {  // => overrides src/main/groovy/harbor/wharf/Weighed.groovy::Weighed.weight
        crates.sum { it.weight() } ?: 0  // => call src/main/groovy/harbor/wharf/Crate.groovy::Crate.weight; field ::Hold.crates
    }

    Crate heaviest() {  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate
        crates.max { it.kilos }  // => field ::Hold.crates; field src/main/groovy/harbor/wharf/Crate.groovy::Crate.kilos
    }
}

class Barrel extends Crate {  // => inherits src/main/groovy/harbor/wharf/Crate.groovy::Crate
    Barrel(String name) {
        super(name, 5)  // => call src/main/groovy/harbor/wharf/Crate.groovy::Crate.constructor
    }

    int roll() {
        kilos * 2  // => field src/main/groovy/harbor/wharf/Crate.groovy::Crate.kilos
    }

    @Override
    int weight() {  // => overrides src/main/groovy/harbor/wharf/Crate.groovy::Crate.weight
        super.weight() + 1  // => call src/main/groovy/harbor/wharf/Crate.groovy::Crate.weight
    }
}
