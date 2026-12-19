/**
 * Signals
 * DO NOT MODIFY - This file has been generated using oazapfts.
 */
import * as Oazapfts from '@oazapfts/runtime';
import * as QS from '@oazapfts/runtime/query';

export const defaults: Oazapfts.Defaults<Oazapfts.CustomHeaders> = {
  headers: {},
  baseUrl: 'http://signal-api:8000',
};
const oazapfts = Oazapfts.runtime(defaults);  // => ref ::defaults

export function readLamp({ lampId }: { lampId: number }, opts?: Oazapfts.RequestOpts) {
  return oazapfts.ok(oazapfts.fetchJson<{ status: 200; data: unknown }>(`/lamps/${encodeURIComponent(lampId)}`, {  // => ref ::oazapfts; web signal-api:app/lamps.py::read_lamp
    ...opts
  }));
}

export function dimLamp({ lampId, level }: { lampId: number; level: number }, opts?: Oazapfts.RequestOpts) {
  return oazapfts.ok(oazapfts.fetchText(`/lamps/${encodeURIComponent(lampId)}/dim`, oazapfts.json({ ...opts, method: 'POST', body: level })));  // => ref ::oazapfts; web signal-api:app/lamps.py::dim_lamp
}

// The query string comes right after the path.
export function listLamps({ room }: { room?: string } = {}, opts?: Oazapfts.RequestOpts) {
  return oazapfts.ok(oazapfts.fetchJson(`/lamps${QS.query(QS.explode({ room }))}`, { ...opts }));  // => ref ::oazapfts; web signal-api:app/lamps.py::list_lamps
}
