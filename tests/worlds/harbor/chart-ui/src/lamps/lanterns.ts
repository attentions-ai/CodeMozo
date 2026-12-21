import { getSignals } from '../lanterns/signals';
import { readSignal } from '../api/signals';

export function lantern(signalId: number) {
  const signals = getSignals();
  return signals.readSignal(signalId);  // => web signal-api:app/main.py::read_signal
}

export function lanternLamp(lampId: number) {
  return getSignals().readLamp(lampId);  // => web signal-api:app/lamps.py::read_lamp
}

// What the call gives back is no client.
export function signalName(signalId: number) {
  return readSignal(signalId).then((signal) => signal.name);  // => web signal-api:app/main.py::read_signal
}
