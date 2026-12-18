import 'package:meta/meta.dart';

/// Anything that floats and carries people
abstract class Vessel {
  final String name;
  int _knots = 0;

  Vessel(this.name);  // => field ::Vessel.name

  int get knots => _knots;  // => field ::Vessel._knots

  void depart();

  @mustCallSuper
  void moor() {
    _knots = 0;  // => field ::Vessel._knots
  }

  void speedUp(int by) {
    _knots += by;  // => field ::Vessel._knots
  }

  String describe() => '$name at $knots knots';  // => field ::Vessel.name; ref ::Vessel.knots
}

/// Something that sells seats
abstract interface class Bookable {
  void book(String seat);
}

/// A vessel that writes down what it does
mixin Logged on Vessel {  // => inherits ::Vessel
  final List<String> entries = [];

  void log(String entry) {
    entries.add('$name: $entry');  // => field ::Logged.entries; field ::Vessel.name
  }
}

enum Weather {
  calm(1),  // => call ::Weather.constructor
  breeze(4),  // => call ::Weather.constructor
  gale(9);  // => call ::Weather.constructor

  final int force;

  const Weather(this.force);  // => field ::Weather.force

  bool get rough => force > 6;  // => field ::Weather.force

  static Weather forForce(int force) => force > 6 ? gale : calm;  // => field ::Weather.calm; field ::Weather.gale; ref ::Weather
}

/// Sounds the horn of the harbor. Its code is not written in Dart.
external void soundHorn(int blasts);
