package harbor.buoy;

public record Signal(Color color, String from) {  // => ref src/main/java/harbor/buoy/Color.java::Color
    public boolean urgent() {
        return color == Color.RED;  // => ref src/main/java/harbor/buoy/Color.java::Color; ref ::Signal.color; field src/main/java/harbor/buoy/Color.java::Color.RED
    }
}
