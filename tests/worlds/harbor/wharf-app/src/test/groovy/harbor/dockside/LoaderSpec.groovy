package harbor.dockside

import spock.lang.Specification

class LoaderSpec extends Specification {
    def "a loaded crate is counted"() {
        given:
        def loader = new Loader()  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader

        when:
        loader.load 'tea', 3  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.load

        then:
        loader.heavy() == 0  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.heavy
    }

    def "a new loader holds nothing"() {
        given:
        def loader = loader()  // => call ::LoaderSpec.loader

        expect:
        loader.heavy() == 0  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.heavy
    }

    Loader loader() {  // => ref src/main/groovy/harbor/dockside/Loader.groovy::Loader
        new Loader()  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader
    }

    def "a loader takes many crates"() {
        given:
        def loader = loaderWith('tea', 'salt', 'rope')  // => call ::LoaderSpec.loaderWith

        expect:
        loader.heavy() == 0  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.heavy
    }

    Loader loaderWith(String... names) {  // => ref src/main/groovy/harbor/dockside/Loader.groovy::Loader
        def loader = loader()  // => call ::LoaderSpec.loader
        names.each { loader.load(it, 1) }  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.load
        loader
    }

    def "a loader takes a named crate"() {
        expect:
        loaderNamed(name: 'tea', kilos: 3).heavy() == 0  // => call ::LoaderSpec.loaderNamed; call src/main/groovy/harbor/dockside/Loader.groovy::Loader.heavy
    }

    Loader loaderNamed(Map crate) {  // => ref src/main/groovy/harbor/dockside/Loader.groovy::Loader
        def loader = loader()  // => call ::LoaderSpec.loader
        loader.load(crate.name as String, crate.kilos as int)  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.load
        loader
    }
}
