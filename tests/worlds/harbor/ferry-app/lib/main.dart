import 'package:flutter/widgets.dart';
import 'package:ferry_kit/ferry_kit.dart';  // => import ferry-kit:lib/ferry_kit.dart

import 'harbor/crossing.dart';  // => import lib/harbor/crossing.dart

void main() {
  runApp(FerryBoard(Crossing.today()));  // => call ::FerryBoard; call ::FerryBoard.constructor; call lib/harbor/crossing.dart::Crossing.today
}

class FerryBoard extends StatelessWidget {
  final Crossing crossing;  // => ref lib/harbor/crossing.dart::Crossing

  const FerryBoard(this.crossing, {super.key});  // => field ::FerryBoard.crossing

  @override
  Widget build(BuildContext context) {
    final Ferry ferry = crossing.ferry;  // => field ::FerryBoard.crossing; field lib/harbor/crossing.dart::Crossing.ferry; ref ferry-kit:lib/src/ferry.dart::Ferry
    return Text(ferry.describe());  // => call ferry-kit:lib/src/vessel.dart::Vessel.describe
  }
}
