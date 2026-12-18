public class TideReading implements Comparable {
    public TideTable.Kind kind { get; private set; }  // => ref force-app/main/default/classes/TideTable.cls::TideTable.Kind

    public Decimal metres {
        get { return TideMath.round(level); }  // => call force-app/main/default/classes/TideMath.cls::TideMath.round; field ::TideReading.level
    }

    private Decimal level = 0;

    public TideReading(TideTable.Kind kind) {  // => ref force-app/main/default/classes/TideTable.cls::TideTable.Kind
        this.kind = kind;  // => field ::TideReading.kind
    }

    public Integer compareTo(Object other) {
        return 0;
    }
}
