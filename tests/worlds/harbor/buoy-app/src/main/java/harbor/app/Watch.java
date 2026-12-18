package harbor.app;

import harbor.buoy.*;
import harbor.buoy.Beacon.Lens;  // => import buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.Lens
import harbor.charts.Chart;  // => import charts/src/main/java/harbor/charts/Chart.java::Chart
import java.util.List;
import java.util.function.Consumer;

import static harbor.buoy.Lamps.bright;  // => import buoy-core:src/main/java/harbor/buoy/Lamps.java::Lamps.bright

public class Watch {
    private final List<Beacon> beacons = Lamps.all();  // => call buoy-core:src/main/java/harbor/buoy/Lamps.java::Lamps.all; ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon

    public void run() {
        Beacon beacon = beacon("north");  // => call ::Watch.beacon; ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon
        beacon.flash().signal().urgent();  // => call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.flash; call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.signal; call buoy-core:src/main/java/harbor/buoy/Signal.java::Signal.urgent
        bright("south").flash(2, "fog");  // => call buoy-core:src/main/java/harbor/buoy/Lamps.java::Lamps.bright; call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.flash
        beacons.forEach(b -> b.flash());  // => call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.flash; field ::Watch.beacons
        Consumer<Beacon> each = b -> b.signal();  // => ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon; call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.signal
        beacons.stream().map(Beacon::signal).filter(Signal::urgent).count();  // => ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.signal; ref buoy-core:src/main/java/harbor/buoy/Signal.java::Signal.urgent; field ::Watch.beacons
        new Keeper() {  // => call buoy-core:src/main/java/harbor/buoy/Keeper.java::Keeper; inherits buoy-core:src/main/java/harbor/buoy/Keeper.java::Keeper; ref ::Watch.run.Keeper$21
            @Override
            public void watch(Beacon seen) {  // => overrides buoy-core:src/main/java/harbor/buoy/Keeper.java::Keeper.watch; ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon
                seen.flash();  // => call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.flash
            }
        }.rest();  // => call buoy-core:src/main/java/harbor/buoy/Keeper.java::Keeper.rest
        int depth = Chart.depth("north") + new Lens().focus();  // => call charts/src/main/java/harbor/charts/Chart.java::Chart.depth; call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.Lens; call buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon.Lens.focus
        Object any = beacon;
        any.toString();
    }

    private Beacon beacon(String label) {  // => ref buoy-core:src/main/java/harbor/buoy/Beacon.java::Beacon
        return new Strobe().flash(1);  // => call buoy-core:src/main/java/harbor/buoy/Strobe.java::Strobe; call buoy-core:src/main/java/harbor/buoy/Strobe.java::Strobe.constructor; call buoy-core:src/main/java/harbor/buoy/Strobe.java::Strobe.flash
    }
}
