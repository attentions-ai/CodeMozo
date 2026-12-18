package harbor.app;

import org.springframework.boot.context.properties.ConfigurationProperties;

// Spring gives each field the setting of its name, after the prefix.
@ConfigurationProperties(prefix = "buoy")
public class BuoyProperties {
    private String lightColor;  // => setting src/main/resources/application.yml::buoy.light-color; setting .env::BUOY_LIGHTCOLOR
    private int blinkRate;  // => setting src/main/resources/application.yml::buoy.blink-rate
    private int unset;
}
