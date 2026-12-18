import 'route.dart';  // => import lib/src/route.dart

part 'ticket_fare.dart';  // => import lib/src/ticket_fare.dart

/// What a buyer does with a ticket once it is sold
typedef Boarding = void Function(Ticket ticket);  // => ref ::Ticket

class Ticket {
  static const int fee = 5;

  final Route route;  // => ref lib/src/route.dart::Route
  final int seat;

  Ticket(this.route, this.seat);  // => field ::Ticket.route; field ::Ticket.seat

  int get price => _fare(route);  // => call lib/src/ticket_fare.dart::_fare; field ::Ticket.route
}

/// The part of a ticket that the buyer keeps. Stubs sort as dart:core's Comparable says.
abstract class Stub implements Comparable<Stub> {}

class PaperStub implements Stub {  // => inherits ::Stub
  @override
  int compareTo(Stub other) => 0;  // => ref ::Stub
}

/// Tickets sold together, as to a family
class Bundle<T> {
  final List<T> tickets;

  Bundle.of(this.tickets);  // => field ::Bundle.tickets
}

/// What a ticket says on its face. Each kind of ticket writes it down its own way.
abstract class Face {
  String get seat;
}

/// A face printed on paper: its field is the getter of Face.
class PrintedFace extends Face {  // => inherits ::Face
  @override
  final String seat;

  PrintedFace(this.seat);  // => call ::Face; field ::PrintedFace.seat

  String read() => 'seat $seat';  // => field ::PrintedFace.seat
}
