public class BerthPlanner extends BerthBase {  // => call force-app/main/default/classes/BerthBase.cls::BerthBase; inherits force-app/main/default/classes/BerthBase.cls::BerthBase
    public void plan(String port) {
        TideReading now = tidetable.FORPORT(port).Reading();  // => ref tide-kit:force-app/main/default/classes/TideReading.cls::TideReading; call tide-kit:force-app/main/default/classes/TideTable.cls::TideTable.forPort; call tide-kit:force-app/main/default/classes/TideTable.cls::TideTable.reading
        Decimal depth = now.metres;  // => ref tide-kit:force-app/main/default/classes/TideReading.cls::TideReading.metres
        if (now.kind == TideTable.Kind.LOW) {  // => ref tide-kit:force-app/main/default/classes/TideTable.cls::TideTable.Kind; field tide-kit:force-app/main/default/classes/TideReading.cls::TideReading.kind
            warn(depth);  // => call force-app/main/default/classes/BerthBase.cls::BerthBase.warn
        }
        List<TideReading> week = TideTable.forPort(port).history(7);  // => ref tide-kit:force-app/main/default/classes/TideReading.cls::TideReading; call tide-kit:force-app/main/default/classes/TideTable.cls::TideTable.forPort; call tide-kit:force-app/main/default/classes/TideTable.cls::TideTable.history
        week.get(0).compareTo(now);  // => call tide-kit:force-app/main/default/classes/TideReading.cls::TideReading.compareTo
        insert new Berth__c(Name = port);
    }
}
