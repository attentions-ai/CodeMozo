import 'package:ferry_kit/ferry_kit.dart' show Ferry, Deck, Weather;  // => import ferry-kit:lib/src/ferry.dart::Deck; import ferry-kit:lib/src/ferry.dart::Ferry; import ferry-kit:lib/src/vessel.dart::Weather

/// A ferry that crosses after dark, with lamps on its decks
class NightFerry extends Ferry {  // => inherits ferry-kit:lib/src/ferry.dart::Ferry
  int lights = 2;

  NightFerry(String name) : super(name, decks: [Deck(1), Deck.empty()]);  // => call ferry-kit:lib/src/ferry.dart::Deck; call ferry-kit:lib/src/ferry.dart::Deck.constructor; call ferry-kit:lib/src/ferry.dart::Deck.empty; call ferry-kit:lib/src/ferry.dart::Ferry; call ferry-kit:lib/src/ferry.dart::Ferry.constructor

  String lamp() => lights > 0 ? 'lit' : 'dark';  // => field ::NightFerry.lights

  /// The name of the ferry, as its lamps show it
  String lampName() => '${super.name} by night';  // => field ferry-kit:lib/src/vessel.dart::Vessel.name

  @override
  void depart() {  // => overrides ferry-kit:lib/src/ferry.dart::Ferry.depart
    if (weather == Weather.gale) {  // => field ferry-kit:lib/src/ferry.dart::Ferry.weather; field ferry-kit:lib/src/vessel.dart::Weather.gale; ref ferry-kit:lib/src/vessel.dart::Weather
      return;
    }
    super.depart();  // => call ferry-kit:lib/src/ferry.dart::Ferry.depart
    lowest.load(lights);  // => call ferry-kit:lib/src/ferry.dart::Deck.load; field ::NightFerry.lights; ref ferry-kit:lib/src/ferry.dart::Ferry.lowest
  }
}
