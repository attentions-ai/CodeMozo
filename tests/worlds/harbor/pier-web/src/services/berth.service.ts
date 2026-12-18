import { Vessel, Lift, Voyage } from '@harbor/pier-kit';  // => import pier-kit:src/ships.ts::Vessel; import pier-kit:src/cranes.ts::Crane; import pier-kit:src/ships.ts::Voyage
import makeKit from '@harbor/pier-kit';  // => import pier-kit:src/index.ts::makeKit

export class BerthService {
  constructor(private readonly lift: Lift) {}  // => ref pier-kit:src/cranes.ts::Crane

  dock(ship: Vessel): Voyage {  // => ref pier-kit:src/ships.ts::Vessel; ref pier-kit:src/ships.ts::Voyage
    this.lift.raise(ship);  // => call pier-kit:src/cranes.ts::Crane.raise; field ::BerthService.lift
    return ship.sail();  // => call pier-kit:src/ships.ts::Vessel.sail
  }

  open(name: string): Voyage {  // => ref pier-kit:src/ships.ts::Voyage
    const ship = makeKit(name);  // => call pier-kit:src/index.ts::makeKit
    return this.dock(ship);  // => call ::BerthService.dock
  }
}
