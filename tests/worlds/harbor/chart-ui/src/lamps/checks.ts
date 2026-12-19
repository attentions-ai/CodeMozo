import { readLampResponse } from '../checks/signals';
import { fetchBrightLamp } from '../beacons/signals';

export function checkLamp(answer: unknown) {
  return readLampResponse.parse(answer);
}

export function brightLamp() {
  return fetchBrightLamp();  // ??
}
