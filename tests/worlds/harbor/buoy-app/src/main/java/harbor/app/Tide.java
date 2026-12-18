package harbor.app;

public class Tide {
    public String hour() {
        return System.getenv("TIDE_HOUR");  // => setting .env::TIDE_HOUR
    }

    // All the settings, as a map
    public int port() {
        return Integer.parseInt(System.getenv().getOrDefault("TIDE_PORT", "80"));  // => setting .env::TIDE_PORT
    }

    public boolean hasHour() {
        return System.getenv().containsKey("TIDE_HOUR");  // => setting .env::TIDE_HOUR
    }

    public String unset() {
        return System.getenv("TIDE_UNSET");
    }
}
