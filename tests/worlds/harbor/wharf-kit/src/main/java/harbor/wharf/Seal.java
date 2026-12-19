package harbor.wharf;

public class Seal {
    public static String stamp(Crate crate) {  // => ref src/main/groovy/harbor/wharf/Crate.groovy::Crate
        return Tally.tag(crate);  // => call src/main/groovy/harbor/wharf/Tally.groovy::Tally.tag
    }
}
