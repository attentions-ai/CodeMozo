public with sharing class TideTable {
    public enum Kind { HIGH, LOW }

    private String port;

    public TideTable(String port) {
        this.port = port;  // => field ::TideTable.port
    }

    public static TideTable forPort(String port) {  // => ref ::TideTable
        return new TideTable(port);  // => call ::TideTable; call ::TideTable.constructor
    }

    public TideReading reading() {  // => ref force-app/main/default/classes/TideReading.cls::TideReading
        return new TideReading(Kind.HIGH);  // => call force-app/main/default/classes/TideReading.cls::TideReading; call force-app/main/default/classes/TideReading.cls::TideReading.constructor; ref ::TideTable.Kind
    }

    public List<TideReading> history(Integer days) {  // => ref force-app/main/default/classes/TideReading.cls::TideReading
        List<TideReading> out = new List<TideReading>();  // => ref force-app/main/default/classes/TideReading.cls::TideReading
        for (Tide_Log__c row : [SELECT Level__c FROM Tide_Log__c WHERE Port__c = :port LIMIT :days]) {  // => field ::TideTable.port
            out.add(new TideReading(Kind.LOW));  // => call force-app/main/default/classes/TideReading.cls::TideReading; call force-app/main/default/classes/TideReading.cls::TideReading.constructor; ref ::TideTable.Kind
        }
        return out;
    }
}
