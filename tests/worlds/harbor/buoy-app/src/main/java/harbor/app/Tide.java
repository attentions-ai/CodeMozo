package harbor.app;

public class Tide {
    public String hour() {
        return System.getenv("TIDE_HOUR");  // => setting .env::TIDE_HOUR
    }

    public String unset() {
        return System.getenv("TIDE_UNSET");
    }
}
