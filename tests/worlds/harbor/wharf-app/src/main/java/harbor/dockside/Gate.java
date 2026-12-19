package harbor.dockside;

import harbor.wharf.Crate;  // => import wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate

public class Gate {
    public boolean open(Loader loader) {  // => ref src/main/groovy/harbor/dockside/Loader.groovy::Loader
        loader.load(Crate.of("rope"));  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.load; call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.of
        return loader.heavy() > 0;  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.heavy
    }
}
