import { BerthService } from '@app/services/berth.service';  // => import src/services/berth.service.ts::BerthService
import { Lift, Vessel, Tally } from '@harbor/pier-kit';  // => import pier-kit:src/cranes.ts::Crane; import pier-kit:src/ships.ts::Vessel; import pier-kit:src/legacy/tally.js::Tally

const tools = {
  count(ships: Vessel[]): number {  // => ref pier-kit:src/ships.ts::Vessel
    const tally = new Tally();  // => call pier-kit:src/legacy/tally.js::Tally; call pier-kit:src/legacy/tally.js::Tally.constructor
    ships.forEach(() => tally.add());  // => call pier-kit:src/legacy/tally.js::Tally.add
    return tally.count;  // => field pier-kit:src/legacy/tally.js::Tally.count
  },
};

export async function main(): Promise<number> {
  const service = new BerthService(new Lift());  // => call src/services/berth.service.ts::BerthService; call src/services/berth.service.ts::BerthService.constructor; call pier-kit:src/cranes.ts::Crane
  const ships = ['a', 'b'].map((name) => Vessel.make(name));  // => call pier-kit:src/ships.ts::Vessel.make
  for (const ship of ships) {
    service.dock(ship).log();  // => call src/services/berth.service.ts::BerthService.dock; call pier-kit:src/ships.ts::Voyage.log
  }
  return tools.count(ships);  // => call ::tools.count
}
