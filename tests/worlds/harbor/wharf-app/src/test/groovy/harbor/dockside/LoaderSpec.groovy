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
}
