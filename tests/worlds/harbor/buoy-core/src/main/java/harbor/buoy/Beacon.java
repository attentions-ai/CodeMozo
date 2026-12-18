package harbor.buoy;

public class Beacon {
    protected final String label;
    private int flashes;

    public Beacon(String label) {
        this.label = label;  // => field ::Beacon.label
    }

    public Beacon flash() {  // => ref ::Beacon
        flashes++;  // => field ::Beacon.flashes
        return this;
    }

    public Beacon flash(int times, String why) {  // => ref ::Beacon
        return flash();
    }

    public Signal signal() {  // => ref src/main/java/harbor/buoy/Signal.java::Signal
        return new Signal(Color.RED, label);  // => call src/main/java/harbor/buoy/Signal.java::Signal; call src/main/java/harbor/buoy/Signal.java::Signal.constructor; ref src/main/java/harbor/buoy/Color.java::Color; field ::Beacon.label; field src/main/java/harbor/buoy/Color.java::Color.RED
    }

    public static class Lens {
        public int focus() {
            return 3;
        }
    }
}
