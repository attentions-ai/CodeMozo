part of 'ticket.dart';  // => import lib/src/ticket.dart

int _fare(Route route) => route.miles * 2 + Ticket.fee;  // => field lib/src/route.dart::Route.miles; field lib/src/ticket.dart::Ticket.fee; ref lib/src/route.dart::Route; ref lib/src/ticket.dart::Ticket
