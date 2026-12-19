package harbor.dockside

import harbor.wharf.Barrel  // => import wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Barrel
import harbor.wharf.Crate  // => import wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
import harbor.wharf.Crate as Box  // => import wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
import harbor.wharf.Seal  // => import wharf-kit:src/main/java/harbor/wharf/Seal.java::Seal
import harbor.wharf.Tide  // => import wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide
import static harbor.wharf.Tally.count  // => import wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tally.count
import groovy.transform.CompileStatic

@CompileStatic
class Loader {
    private final List<Crate> loaded = []  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
    Barge barge = new Barge(4)  // => call src/main/groovy/harbor/dockside/Barge.groovy::Barge; call src/main/groovy/harbor/dockside/Barge.groovy::Barge.constructor; ref src/main/groovy/harbor/dockside/Barge.groovy::Barge
    Tide tide = Tide.LOW  // => field wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide.LOW; ref wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide
    Closure<Boolean> fits = { Crate c -> c.kilos < Crate.LIMIT }  // => field wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.LIMIT; field wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.kilos; ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate

    void load(Crate crate) {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        loaded << crate  // => field ::Loader.loaded
        barge.stow(crate)  // => call src/main/groovy/harbor/dockside/Barge.groovy::Barge.stow; field ::Loader.barge
        crate.lash()  // => call wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing.lash
    }

    void load(String name, int kilos) {
        load(new Box(name, kilos))  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate; call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.constructor
    }

    int heavy() {
        count(loaded)  // => call wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tally.count; field ::Loader.loaded
    }

    List<String> names() {
        loaded.collect { c -> c.name.toUpperCase() }  // => field ::Loader.loaded; field wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.name
    }

    Crate first() {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        def found = loaded.find { it.heavy() }  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.heavy; field ::Loader.loaded
        found?.label('first')  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.label
    }

    void shift() {
        loaded*.lash()  // => call wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing.lash; field ::Loader.loaded
        loaded.each { crate ->  // => field ::Loader.loaded
            println "${crate.name} weighs $crate.kilos"  // => field wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.kilos; field wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.name
        }
        loaded.eachWithIndex { Crate c, int i -> c.label("n$i") }  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.label; field ::Loader.loaded; ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
    }

    def check(Object thing) {
        if (thing instanceof Barrel) {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Barrel
            thing.roll()  // => call wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Barrel.roll
        }
        (thing as Crate).heavy()  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.heavy; ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
    }

    def poke(thing) {
        thing.lash()  // ??
    }

    def watch() {
        switch (tide) {  // => field ::Loader.tide
            case Tide.HIGH:  // => field wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide.HIGH; ref wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide
                return tide.rising()  // => call wharf-kit:src/main/groovy/harbor/wharf/Tally.groovy::Tide.rising; field ::Loader.tide
            default:
                return Seal.stamp(loaded[0])  // => call wharf-kit:src/main/java/harbor/wharf/Seal.java::Seal.stamp; field ::Loader.loaded
        }
    }

    Manifest manifest() {  // => ref src/main/groovy/harbor/dockside/Manifest.groovy::Manifest
        new Manifest(port: 'north', lines: loaded.size())  // => call src/main/groovy/harbor/dockside/Manifest.groovy::Manifest; field src/main/groovy/harbor/dockside/Manifest.groovy::Manifest.lines; field src/main/groovy/harbor/dockside/Manifest.groovy::Manifest.port; field ::Loader.loaded
    }

    static String port() {
        System.getenv('WHARF_PORT') ?: '8080'  // => setting .env::WHARF_PORT
    }

    void loadAll(Crate... crates) {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        crates.each { load(it) }  // => call ::Loader.load
    }

    void loadPair(Crate first, Crate second) {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        loadAll(first, second)  // => call ::Loader.loadAll
    }

    Crate last  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate

    Crate keep(String name) {  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        def crate = loaded[0] = Crate.of(name)  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.of; field ::Loader.loaded
        crate.lash()  // => call wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing.lash
        barge.stow(last = crate)  // => call src/main/groovy/harbor/dockside/Barge.groovy::Barge.stow; field ::Loader.barge; field ::Loader.last
        return last = Crate.of(name)  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.of; field ::Loader.last
    }

    boolean weighs(Object thing) {
        def crate = (Crate)(Object)thing  // => ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        crate.heavy()  // => call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.heavy
    }
}
