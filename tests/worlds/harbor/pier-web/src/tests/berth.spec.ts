import { BerthService } from '../services/berth.service';  // => import src/services/berth.service.ts::BerthService
import { Lift, Vessel } from '@harbor/pier-kit';  // => import pier-kit:src/cranes.ts::Crane; import pier-kit:src/ships.ts::Vessel

describe('berths', () => {
  let service: BerthService;  // => ref src/services/berth.service.ts::BerthService

  class FakeLift extends Lift {  // => inherits pier-kit:src/cranes.ts::Crane
    raise(ship: Vessel): Vessel {  // => ref pier-kit:src/ships.ts::Vessel; overrides pier-kit:src/cranes.ts::Crane.raise
      return ship;
    }
  }

  beforeEach(() => {
    service = new BerthService(new FakeLift());  // => call src/services/berth.service.ts::BerthService; call src/services/berth.service.ts::BerthService.constructor; call ::FakeLift
  });

  it('docks a ship', () => {
    service.dock(new Vessel('a'));  // => call src/services/berth.service.ts::BerthService.dock; call pier-kit:src/ships.ts::Vessel; call pier-kit:src/ships.ts::Vessel.constructor
  });
});
