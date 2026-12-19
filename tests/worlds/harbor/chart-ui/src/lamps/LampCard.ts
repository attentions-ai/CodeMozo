import { useReadLamp, readSignal, getReadShelfQueryOptions, getReadLampQueryKey, useReadAnchor } from '../api/signals';
import * as signals from '@/api/signals';

export function LampCard(lampId: number) {
  return useReadLamp(lampId);  // => web signal-api:app/lamps.py::read_lamp
}

export function showSignal(signalId: number) {
  return readSignal(signalId);  // => web signal-api:app/main.py::read_signal
}

// No route serves the shelf, so the call goes to the operation of the contract.
export function shelfOptions(lampId: number) {
  return getReadShelfQueryOptions(lampId);  // => web signal-api:openapi.yaml::GET /shelf/{lampId}
}

// A query key sends nothing.
export function lampKey(lampId: number) {
  return getReadLampQueryKey(lampId);
}

// The contract has no operation of that name.
export function anchor(anchorId: number) {
  return useReadAnchor(anchorId);  // ??
}

export function lampLog(lampId: number, name: string) {
  return signals.readLog(lampId, name);  // => web signal-api:app/lamps.py::read_log
}
