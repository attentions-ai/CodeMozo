package harbor.buoy;

public enum Color {
    RED("r"),  // => call ::Color.constructor
    GREEN("g");  // => call ::Color.constructor

    private final String letter;

    Color(String letter) {
        this.letter = letter;  // => field ::Color.letter
    }
}
