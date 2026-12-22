import { readTally, dropTally, listTallies } from './tally';

export function tally(tallyId: number) {
  return readTally({ path: { tallyId } });  // => web tally-api:app/main.py::read_tally
}

// No route serves these, so the calls go to the operations, which another file of the contract writes.
export function drop(tallyId: number) {
  return dropTally({ path: { tallyId } });  // => web tally-api:openapi.yaml::DELETE /tallies/{tallyId}
}

export function tallies() {
  return listTallies();  // => web tally-api:openapi.yaml::GET /tallies
}
