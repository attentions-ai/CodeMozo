/// How fast a ferry crosses, in miles an hour
const int cruising = 15;

class Route {
  final String from;
  final String to;
  final int miles;

  const Route(this.from, this.to, this.miles);  // => field ::Route.from; field ::Route.miles; field ::Route.to

  Route.back(Route other) : this(other.to, other.from, other.miles);  // => call ::Route.constructor; field ::Route.from; field ::Route.miles; field ::Route.to; ref ::Route
}

extension RouteTimes on Route {  // => ref ::Route
  Duration get time => Duration(minutes: miles * 60 ~/ cruising);  // => field ::Route.miles; ref ::cruising

  String label() => '$from to $to';  // => field ::Route.from; field ::Route.to
}

Route plan(String from, String to) => Route(from, to, 10);  // => call ::Route; call ::Route.constructor; ref ::Route

/// The way back of a route
extension RouteBack on Route {  // => ref ::Route
  Route get reverse => Route.back(this);  // => call ::Route.back; ref ::Route

  /// `label` is the one of RouteTimes, for the same route.
  String there() => label();  // => call ::RouteTimes.label

  String home() => reverse.label();  // => call ::RouteTimes.label; ref ::RouteBack.reverse
}
