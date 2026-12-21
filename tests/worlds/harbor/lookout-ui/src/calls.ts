import { client, readLamp, readSignal, readAnchor } from './client';
import { readLogOptions, readLampQueryKey } from './client/@tanstack/react-query.gen';
import { LampsService } from './sdk';
import { fetchBrightLamp } from './named';

client.setConfig({ baseUrl: '/api' });

export function lamp(lampId: number) {
  return readLamp({ path: { lampId } });  // => web signal-api:app/lamps.py::read_lamp
}

export function signal(signalId: number) {
  return readSignal({ path: { signalId } });  // => web signal-api:app/main.py::read_signal
}

export function logOptions(lampId: number, name: string) {
  return readLogOptions({ path: { lampId, name } });  // => web signal-api:app/lamps.py::read_log
}

// A query key sends nothing.
export function lampKey(lampId: number) {
  return readLampQueryKey({ path: { lampId } });
}

// The contract has no operation of that name.
export function anchor() {
  return readAnchor();  // ??
}

// A function of the class that hey-api writes for a tag
export function shelf(lampId: number) {
  return LampsService.readShelf({ path: { lampId } });  // => web signal-api:openapi.yaml::GET /shelf/{lampId}
}

export function brightLamp() {
  return fetchBrightLamp();  // ??
}
