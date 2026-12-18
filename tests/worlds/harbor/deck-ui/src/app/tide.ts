export function tideHour(): string | undefined {
  return process.env.TIDE_HOUR;  // => setting .env::TIDE_HOUR
}

export function tideName(): string | undefined {
  return process.env["TIDE_NAME"] ?? process.env.TIDE_UNSET;  // => setting .env::TIDE_NAME
}

export function viteTide(): string {
  return import.meta.env.VITE_TIDE;  // => setting .env::VITE_TIDE
}

export function hasTide(): boolean {
  return "TIDE_NAME" in process.env;  // => setting .env::TIDE_NAME
}
