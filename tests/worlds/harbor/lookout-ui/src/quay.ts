import { BerthsApi } from './berths/api';  // => import src/berths/api.ts::BerthsApi
import { DefaultApi as PiersApi } from './piers';

const berths = new BerthsApi();  // => call src/berths/api.ts::BerthsApi

export function showBerth(berthId: string) {
  return berths.readBerth(berthId);  // => ref ::berths; call src/berths/api.ts::BerthsApi.readBerth
}

// Only a part of this client is kept in the repository. The class is one that the tool writes.
export function showPier(berthId: string) {
  return new PiersApi().readBerth(berthId);  // => web berths:app/routes/berth_routes.py::read_berth
}
