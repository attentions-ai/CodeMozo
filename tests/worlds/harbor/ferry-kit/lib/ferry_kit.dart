/// Ferries, their decks and the routes they cross.
library;

export 'src/vessel.dart';  // => import lib/src/vessel.dart
export 'src/ferry.dart' show Ferry, Deck, Lounge;  // => import lib/src/ferry.dart::Deck; import lib/src/ferry.dart::Ferry; import lib/src/ferry.dart::Lounge
export 'src/route.dart';  // => import lib/src/route.dart
export 'src/ticket.dart';  // => import lib/src/ticket.dart
