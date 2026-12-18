package harbor.app;

import org.springframework.beans.factory.annotation.Value;

public class Lamp {
    @Value("${harbor.name}")  // => setting src/main/resources/application.yml::harbor.name
    private String harbor;

    @Value("${buoy.max-depth:10}")  // => setting src/main/resources/application.yml::buoy.max-depth
    private int depth;

    @Value("${lamp.unset:5}")
    private int unset;
}
