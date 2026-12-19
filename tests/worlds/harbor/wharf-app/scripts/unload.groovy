import harbor.dockside.Loader  // => import src/main/groovy/harbor/dockside/Loader.groovy::Loader
import harbor.wharf.Crate  // => import wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate

def unload(Loader loader, String name) {  // => ref src/main/groovy/harbor/dockside/Loader.groovy::Loader
    loader.load(Crate.of(name))  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.load; call wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate.of
}

def loader = new Loader()  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader
['tea', 'salt'].each { unload(loader, it) }  // => call ::unload; ref ::loader
loader.shift()  // => call src/main/groovy/harbor/dockside/Loader.groovy::Loader.shift; ref ::loader
