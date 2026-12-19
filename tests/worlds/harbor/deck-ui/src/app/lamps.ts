import { LampService } from '../client/sdk.gen';  // => import src/client/sdk.gen.ts::LampService
import { createClient } from '../client/client';  // => import src/client/client/index.ts::createClient

export function showLamp(lampId: number) {
  return LampService.readLamp({ path: { lampId } });  // => call src/client/sdk.gen.ts::LampService.readLamp
}

// Only a file that hey-api wrote makes its client.
const lanterns = createClient({ baseUrl: 'http://signal-api:8000' });  // => call src/client/client/index.ts::createClient

export function readLantern(lampId: number) {
  return lanterns.get({ url: `/lamps/${lampId}` });  // => ref ::lanterns
}
