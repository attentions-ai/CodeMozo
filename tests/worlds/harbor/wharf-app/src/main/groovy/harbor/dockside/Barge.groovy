package harbor.dockside

import harbor.wharf.Crate  // => import wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
import harbor.wharf.Hold  // => import wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold
import harbor.wharf.Lashing  // => import wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing

class Barge extends Hold implements Lashing {  // => inherits wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold; inherits wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing
    final int decks

    Barge(int decks) {  // => call wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold
        this.decks = decks  // => field ::Barge.decks
    }

    @Override
    int room() {  // => overrides wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold.room
        decks * 3 - crates.size()  // => field ::Barge.decks; field wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold.crates
    }

    @Override
    void stow(Crate crate) {  // => overrides wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold.stow; ref wharf-kit:src/main/groovy/harbor/wharf/Crate.groovy::Crate
        crate.lash()  // => call wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing.lash
        super.stow(crate)  // => call wharf-kit:src/main/groovy/harbor/wharf/Hold.groovy::Hold.stow
        lash()  // => call wharf-kit:src/main/groovy/harbor/wharf/Lashing.groovy::Lashing.lash
    }
}
