import 'vessel.dart';  // => import lib/src/vessel.dart

/// A deck of a ferry, with room for cars
class Deck {
  final int level;
  int cars;

  Deck(this.level, {this.cars = 0});  // => field ::Deck.cars; field ::Deck.level

  Deck.empty() : this(0);  // => call ::Deck.constructor

  bool get full => cars >= 40;  // => field ::Deck.cars

  void load(int count) {
    cars += count;  // => field ::Deck.cars
  }
}

/// Seats inside, out of the wind
class Lounge {
  int seats = 20;

  Lounge();

  void open() {
    seats = 30;  // => field ::Lounge.seats
  }
}

class Ferry extends Vessel with Logged implements Bookable {  // => inherits lib/src/vessel.dart::Bookable; inherits lib/src/vessel.dart::Logged; inherits lib/src/vessel.dart::Vessel
  static const int maxDecks = 3;

  final List<Deck> decks;  // => ref ::Deck
  Weather weather = Weather.calm;  // => field lib/src/vessel.dart::Weather.calm; ref lib/src/vessel.dart::Weather

  Ferry(super.name, {this.decks = const []});  // => call lib/src/vessel.dart::Vessel; call lib/src/vessel.dart::Vessel.constructor; field ::Ferry.decks

  Ferry.small(String name) : this(name, decks: [Deck(1)]);  // => call ::Deck; call ::Deck.constructor; call ::Ferry.constructor

  factory Ferry.fromJson(Map<String, Object?> json) {
    return Ferry(json['name'] as String);  // => call ::Ferry; call ::Ferry.constructor
  }

  Deck get lowest => decks.first;  // => field ::Ferry.decks; ref ::Deck

  int get cars {
    var all = 0;
    for (final deck in decks) {  // => field ::Ferry.decks
      all += deck.cars;  // => field ::Deck.cars
    }
    return all;
  }

  bool get roomy => decks.length < maxDecks;  // => field ::Ferry.decks; field ::Ferry.maxDecks

  @override
  void depart() {  // => overrides lib/src/vessel.dart::Vessel.depart
    speedUp(12);  // => call lib/src/vessel.dart::Vessel.speedUp
    log('left with $cars cars');  // => call lib/src/vessel.dart::Logged.log; ref ::Ferry.cars
  }

  @override
  void moor() {  // => overrides lib/src/vessel.dart::Vessel.moor
    super.moor();  // => call lib/src/vessel.dart::Vessel.moor
    for (final deck in decks) {  // => field ::Ferry.decks
      deck.load(-deck.cars);  // => call ::Deck.load; field ::Deck.cars
    }
  }

  @override
  void book(String seat) {  // => overrides lib/src/vessel.dart::Bookable.book
    log('sold $seat');  // => call lib/src/vessel.dart::Logged.log
  }
}
