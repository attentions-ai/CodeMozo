import 'package:capstan/bar.dart';  // => import mobile/lib/bar.dart

int clamp(int turns) => turns < 0 ? 0 : turns;

class Capstan {
  final int bars;
  Capstan(this.bars);  // => field ::Capstan.bars

  int wind(int turns) {
    var done = clamp(turns) + this.rest(turns) + spin();  // => call ::clamp; call ::Capstan.rest; call ::Capstan.spin
    return done + push(1);  // => call mobile/lib/bar.dart::push
  }

  int rest(int n) => n;
  int spin() => bars;  // => field ::Capstan.bars
}

int walk(int Function(int) clamp) => clamp(Capstan(4).wind(2));  // => call ::Capstan; call ::Capstan.constructor; call ::Capstan.wind
