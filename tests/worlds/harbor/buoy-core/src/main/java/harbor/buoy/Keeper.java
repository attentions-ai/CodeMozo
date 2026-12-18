package harbor.buoy;

public abstract class Keeper {
    public abstract void watch(Beacon beacon);  // => ref src/main/java/harbor/buoy/Beacon.java::Beacon

    public Keeper rest() {  // => ref ::Keeper
        return this;
    }
}
