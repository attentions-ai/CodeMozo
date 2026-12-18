import 'package:ferry_kit/ferry_kit.dart';  // => import lib/ferry_kit.dart
import 'package:test/test.dart';

void main() {
  test('a small ferry has one deck', () {
    final ferry = Ferry.small('Puffin');  // => call lib/src/ferry.dart::Ferry.small
    expect(ferry.decks.length, 1);  // => field lib/src/ferry.dart::Ferry.decks
    expect(Weather.forForce(8), Weather.gale);  // => call lib/src/vessel.dart::Weather.forForce; field lib/src/vessel.dart::Weather.gale; ref lib/src/vessel.dart::Weather
  });
}
