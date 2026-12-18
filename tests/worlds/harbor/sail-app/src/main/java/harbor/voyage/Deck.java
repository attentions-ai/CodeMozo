package harbor.voyage;

import harbor.sail.Sail;  // => import sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail

public class Deck {
    public int look(Sail sail) {  // => ref sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail
        new Voyage(3).sail(null);  // => call src/main/kotlin/harbor/voyage/Voyage.kt::Voyage; call src/main/kotlin/harbor/voyage/Voyage.kt::Voyage.constructor; call src/main/kotlin/harbor/voyage/Voyage.kt::Voyage.sail
        return sail.getSize() + sail.getName().length();  // => call sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.getSize; field sail-kit:src/main/kotlin/harbor/sail/Sail.kt::Sail.name
    }
}
