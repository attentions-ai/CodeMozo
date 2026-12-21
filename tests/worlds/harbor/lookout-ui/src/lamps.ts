import { Configuration, LampsApi, SignalsApi } from './signals';
import { DefaultApi } from './docs';
import { DefaultApi as TidesApi } from './tides/api';
import { BuoysApi } from './buoys';

const settings = new Configuration({ basePath: '/api' });
const lamps = new LampsApi(settings);  // => ref ::settings

export function showLamp(lampId: number) {
  return lamps.readLamp(lampId);  // => ref ::lamps; web signal-api:app/lamps.py::read_lamp
}

// No route serves the shelf, so the call goes to the operation of the contract.
export function showShelf(lampId: number) {
  return new LampsApi(settings).readShelf(lampId);  // => ref ::settings; web signal-api:openapi.yaml::GET /shelf/{lampId}
}

// An object of clients: each key is the client that was put there.
const api = { lamps: new LampsApi(settings), signals: new SignalsApi(settings), docs: new DefaultApi() };  // => ref ::settings

export function showSignal(signalId: number) {
  return api.signals.readSignal(signalId);  // => ref ::api; web signal-api:app/main.py::read_signal
}

// The contract of the docs has an operation of the same name. Only the client says which one is meant.
export function signalPage(signalId: number) {
  return api.docs.readSignalRaw({ signalId });  // => ref ::api; web signal-docs:openapi.yaml::GET /signals/{signalId}
}

// The contract has no operation of that name.
export function showAnchor(anchorId: number) {
  return api.lamps.readAnchor(anchorId);  // => ref ::api; ??
}

// The contract of the tides is at an address, so nothing says what its operations are.
export function tide() {
  return new TidesApi().readTide();  // ??
}

// No settings say that a tool writes this folder.
export function buoy() {
  return new BuoysApi().readBuoy(1);
}

// What a call gives back is no client.
export function lampName(lampId: number) {
  return lamps.readLamp(lampId).then((answer) => answer.data.name);  // => ref ::lamps; web signal-api:app/lamps.py::read_lamp
}
