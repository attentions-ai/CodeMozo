package harbor.app;

import harbor.buoy.Light;  // => import buoy-core:src/main/java/harbor/buoy/Light.java::Light

// Native SQL on the tables of buoy-core's entities
public class LightLog {
    static final String LIT = "SELECT id FROM buoy.lights WHERE lit";  // => table buoy-core:src/main/java/harbor/buoy/Light.java::Light
    static final String FOG = "DELETE FROM fog_signal WHERE id = ?";  // => table buoy-core:src/main/java/harbor/buoy/FogSignal.java::FogSignal

    Light first() {  // => ref buoy-core:src/main/java/harbor/buoy/Light.java::Light
        return null;
    }

    // JPQL names the entity, not its table.
    @Query("SELECT l FROM Light l ORDER BY l.id")  // => table buoy-core:src/main/java/harbor/buoy/Light.java::Light
    void lights() {
    }
}
