import { Vessel } from './ships';  // => import src/ships.ts::Vessel

abstract class Machine {
  abstract start(): void;
}

export class Crane extends Machine {  // => inherits ::Machine
  start(): void {}  // => overrides ::Machine.start

  raise(ship: Vessel): Vessel {  // => ref src/ships.ts::Vessel
    this.start();  // => call ::Crane.start
    return ship;
  }
}
