export * from './ships';  // => import src/ships.ts
export { Crane as Lift } from './cranes';  // => import src/cranes.ts::Crane
export { default as Tally } from './legacy/tally.js';  // => import src/legacy/tally.js::Tally
import { Vessel } from './ships';  // => import src/ships.ts::Vessel

export default function makeKit(name: string): Vessel {  // => ref src/ships.ts::Vessel
  return new Vessel(name);  // => call src/ships.ts::Vessel; call src/ships.ts::Vessel.constructor
}
