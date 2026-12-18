import 'package:ferry_kit/ferry_kit.dart';  // => import ferry-kit:lib/ferry_kit.dart
import 'package:ferry_app/harbor/night_ferry.dart';  // => import lib/harbor/night_ferry.dart

import 'manifest.dart' as papers;  // => import lib/harbor/manifest.dart

/// One crossing of a ferry on a route
class Crossing {
  final Ferry ferry;  // => ref ferry-kit:lib/src/ferry.dart::Ferry
  final Route route;  // => ref ferry-kit:lib/src/route.dart::Route
  final List<Ticket> tickets = [];  // => ref ferry-kit:lib/src/ticket.dart::Ticket

  Crossing(this.ferry, this.route);  // => field ::Crossing.ferry; field ::Crossing.route

  factory Crossing.today() {
    final ferry = NightFerry('Tern')  // => call lib/harbor/night_ferry.dart::NightFerry; call lib/harbor/night_ferry.dart::NightFerry.constructor
      ..lights = 4  // => field lib/harbor/night_ferry.dart::NightFerry.lights
      ..log('ready');  // => call ferry-kit:lib/src/vessel.dart::Logged.log
    return Crossing(ferry, plan('Pier', 'Isle'));  // => call ::Crossing; call ::Crossing.constructor; call ferry-kit:lib/src/route.dart::plan
  }

  Duration get time => route.time;  // => field ::Crossing.route; ref ferry-kit:lib/src/route.dart::RouteTimes.time

  Future<Ticket> sell(int seat, {Boarding? then}) async {  // => ref ferry-kit:lib/src/ticket.dart::Boarding; ref ferry-kit:lib/src/ticket.dart::Ticket
    await papers.check(ferry);  // => call lib/harbor/manifest.dart::check; field ::Crossing.ferry
    final ticket = Ticket(route, seat);  // => call ferry-kit:lib/src/ticket.dart::Ticket; call ferry-kit:lib/src/ticket.dart::Ticket.constructor; field ::Crossing.route
    tickets.add(ticket);  // => field ::Crossing.tickets
    ferry.book('$seat');  // => call ferry-kit:lib/src/ferry.dart::Ferry.book; field ::Crossing.ferry
    then?.call(ticket);
    return ticket;
  }

  // `compareTo` is dart:core's, which Stub takes from Comparable: not PaperStub's.
  bool before(Stub a, Stub b) => a.compareTo(b) < 0;  // => ref ferry-kit:lib/src/ticket.dart::Stub

  String seatOf(Face face) => face.seat;  // => ref ferry-kit:lib/src/ticket.dart::Face; ref ferry-kit:lib/src/ticket.dart::Face.seat

  Future<void> run() async {
    final ticket = await sell(1);  // => call ::Crossing.sell
    print('${ticket.price} for ${route.label()}');  // => call ferry-kit:lib/src/route.dart::RouteTimes.label; field ::Crossing.route; ref ferry-kit:lib/src/ticket.dart::Ticket.price
    ferry  // => field ::Crossing.ferry
      ..depart()  // => call ferry-kit:lib/src/ferry.dart::Ferry.depart
      ..moor();  // => call ferry-kit:lib/src/ferry.dart::Ferry.moor
    soundHorn(2);  // => call ferry-kit:lib/src/vessel.dart::soundHorn
    print(PrintedFace('4A').seat);  // => call ferry-kit:lib/src/ticket.dart::PrintedFace; call ferry-kit:lib/src/ticket.dart::PrintedFace.constructor; field ferry-kit:lib/src/ticket.dart::PrintedFace.seat
    print(route.reverse.label());  // => call ferry-kit:lib/src/route.dart::RouteTimes.label; field ::Crossing.route; ref ferry-kit:lib/src/route.dart::RouteBack.reverse
    print(Bundle<Ticket>.of(tickets));  // => call ferry-kit:lib/src/ticket.dart::Bundle.of; field ::Crossing.tickets; ref ferry-kit:lib/src/ticket.dart::Bundle; ref ferry-kit:lib/src/ticket.dart::Ticket
    Ferry.fromJson({'name': 'Gull'}).lowest.load(3);  // => call ferry-kit:lib/src/ferry.dart::Deck.load; call ferry-kit:lib/src/ferry.dart::Ferry.fromJson; ref ferry-kit:lib/src/ferry.dart::Ferry.lowest
  }

  int loadCars(List<Ferry> fleet) {  // => ref ferry-kit:lib/src/ferry.dart::Ferry
    var total = 0;
    for (final f in fleet) {
      total += f.cars;  // => ref ferry-kit:lib/src/ferry.dart::Ferry.cars
    }
    fleet.forEach((f) => f.lowest.load(2));  // => call ferry-kit:lib/src/ferry.dart::Deck.load; ref ferry-kit:lib/src/ferry.dart::Ferry.lowest
    final rough = fleet.where((f) => f.weather.rough);  // => field ferry-kit:lib/src/ferry.dart::Ferry.weather; ref ferry-kit:lib/src/vessel.dart::Weather.rough
    return total + rough.length;
  }

  String sign(Vessel vessel) {  // => ref ferry-kit:lib/src/vessel.dart::Vessel
    if (vessel is NightFerry) {  // => ref lib/harbor/night_ferry.dart::NightFerry
      return vessel.lamp();  // => call lib/harbor/night_ferry.dart::NightFerry.lamp
    }
    return switch (ferry.weather) {  // => field ::Crossing.ferry; field ferry-kit:lib/src/ferry.dart::Ferry.weather
      Weather.gale => 'stay',  // => field ferry-kit:lib/src/vessel.dart::Weather.gale; ref ferry-kit:lib/src/vessel.dart::Weather
      _ => vessel.describe(),  // => call ferry-kit:lib/src/vessel.dart::Vessel.describe
    };
  }

  void answer(Object signal) {
    switch (signal) {
      case NightFerry night:  // => ref lib/harbor/night_ferry.dart::NightFerry
        night.lamp();  // => call lib/harbor/night_ferry.dart::NightFerry.lamp
      default:
        print(signal);
    }
  }
}

/// A lounge kept quiet for those who sleep on the crossing
class QuietLounge extends Lounge {  // => call ferry-kit:lib/src/ferry.dart::Lounge; call ferry-kit:lib/src/ferry.dart::Lounge.constructor; inherits ferry-kit:lib/src/ferry.dart::Lounge
  @override
  void open() {  // => overrides ferry-kit:lib/src/ferry.dart::Lounge.open
    super.open();  // => call ferry-kit:lib/src/ferry.dart::Lounge.open
    seats -= 10;  // => field ferry-kit:lib/src/ferry.dart::Lounge.seats
  }
}

/// What a crossing leaves behind for the harbor master
abstract class Record {}

/// A record with nothing of its own: its constructor calls the one of Record, which the compiler wrote.
class BlankRecord extends Record {}  // => call ::Record; inherits ::Record

/// A record that says what happened
class LogRecord extends Record {  // => inherits ::Record
  final String text;

  LogRecord(this.text);  // => call ::Record; field ::LogRecord.text
}
