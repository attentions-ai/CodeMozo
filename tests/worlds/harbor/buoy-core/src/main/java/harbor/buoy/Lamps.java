package harbor.buoy;

import java.util.List;

public final class Lamps {
    public static Beacon bright(String label) {  // => ref src/main/java/harbor/buoy/Beacon.java::Beacon
        return new Beacon(label);  // => call src/main/java/harbor/buoy/Beacon.java::Beacon; call src/main/java/harbor/buoy/Beacon.java::Beacon.constructor
    }

    public static List<Beacon> all() {  // => ref src/main/java/harbor/buoy/Beacon.java::Beacon
        return List.of(bright("a"), new Flare());  // => call ::Lamps.bright; call src/main/java/harbor/buoy/Flare.java::Flare; call src/main/java/harbor/buoy/Flare.java::Flare.constructor
    }
}
