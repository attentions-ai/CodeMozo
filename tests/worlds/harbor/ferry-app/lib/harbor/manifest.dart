import 'package:ferry_kit/ferry_kit.dart' as kit;  // => import ferry-kit:lib/ferry_kit.dart

/// Checks a vessel against its papers before it leaves
Future<bool> check(kit.Vessel vessel) async {  // => ref ferry-kit:lib/src/vessel.dart::Vessel
  final route = kit.plan('Pier', 'Isle');  // => call ferry-kit:lib/src/route.dart::plan
  return vessel.knots < kit.cruising && route.miles > 0;  // => field ferry-kit:lib/src/route.dart::Route.miles; ref ferry-kit:lib/src/route.dart::cruising; ref ferry-kit:lib/src/vessel.dart::Vessel.knots
}

/// Anything can come in a message, so what it holds is not known.
void poke(dynamic thing) {
  thing.depart();  // ??
}
