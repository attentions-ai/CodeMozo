import { LampsApi, SignalsApi } from './signals';

// A class of clients: each field is the client that was put there.
class Watch {
  lamps = new LampsApi();
  signals: SignalsApi;

  constructor() {
    this.signals = new SignalsApi();  // => field ::Watch.signals
  }

  log(lampId: number, name: string) {
    return this.lamps.readLog(lampId, name);  // => field ::Watch.lamps; web signal-api:app/lamps.py::read_log
  }
}

const watch = new Watch();  // => call ::Watch; call ::Watch.constructor

export function watchSignal(signalId: number) {
  return watch.signals.readSignal(signalId);  // => ref ::watch; field ::Watch.signals; web signal-api:app/main.py::read_signal
}

// An object that a function gives back
function clients() {
  return { lamps: new LampsApi() };
}

export function watchLamp(lampId: number) {
  return clients().lamps.readLamp(lampId);  // => call ::clients; web signal-api:app/lamps.py::read_lamp
}

// The code only says the class of the client. No route serves these lines, so the call goes to the
// operation of the contract.
export function watchLines(api: LampsApi, lampId: number) {
  return api.readLogLines(lampId, 'night');  // => web signal-api:openapi.yaml::GET /lamps/{lampId}/logs/{name}/lines
}

function signals(): SignalsApi {
  return new SignalsApi();
}

export function watchFirst() {
  return signals()  // => call ::signals
    .readSignal(1);  // => web signal-api:app/main.py::read_signal
}
