package harbor.buoy;

public class Strobe extends Beacon {  // => inherits src/main/java/harbor/buoy/Beacon.java::Beacon
    public Strobe() {
        super("strobe");  // => call src/main/java/harbor/buoy/Beacon.java::Beacon.constructor
    }

    public Strobe flash(int times) {  // => ref ::Strobe
        flash();  // => call src/main/java/harbor/buoy/Beacon.java::Beacon.flash
        return this;
    }

    public String tag() {
        return super.label;  // => field src/main/java/harbor/buoy/Beacon.java::Beacon.label
    }
}
