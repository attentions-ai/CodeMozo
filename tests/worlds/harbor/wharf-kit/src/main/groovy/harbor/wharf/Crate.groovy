package harbor.wharf

class Crate implements Weighed, Lashing {  // => inherits src/main/groovy/harbor/wharf/Lashing.groovy::Lashing; inherits src/main/groovy/harbor/wharf/Weighed.groovy::Weighed
    static final int LIMIT = 40
    String name
    int kilos
    List<String> labels = []

    Crate(String name, int kilos = 1) {
        this.name = name  // => field ::Crate.name
        this.kilos = kilos  // => field ::Crate.kilos
    }

    int weight() {  // => overrides src/main/groovy/harbor/wharf/Weighed.groovy::Weighed.weight
        return kilos  // => field ::Crate.kilos
    }

    Crate label(String text) {  // => ref ::Crate
        labels << text  // => field ::Crate.labels
        return this
    }

    boolean heavy() {
        weight() > LIMIT  // => call ::Crate.weight; field ::Crate.LIMIT
    }

    static Crate of(String name) {  // => ref ::Crate
        new Crate(name, 2)  // => call ::Crate; call ::Crate.constructor
    }

    static Crate empty() throws CrateException {  // => ref ::Crate; ref ::CrateException
        throw new CrateException('empty')  // => call ::CrateException; call ::CrateException.constructor
    }
}

class CrateException extends RuntimeException {
    CrateException(String message) {
        super(message)
    }
}
