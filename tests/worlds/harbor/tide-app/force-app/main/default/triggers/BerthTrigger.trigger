trigger BerthTrigger on Berth__c (before insert) {
    new BerthPlanner().plan(Trigger.new[0].Name);  // => call force-app/main/default/classes/BerthPlanner.cls::BerthPlanner; call force-app/main/default/classes/BerthPlanner.cls::BerthPlanner.constructor; call force-app/main/default/classes/BerthPlanner.cls::BerthPlanner.plan
}
