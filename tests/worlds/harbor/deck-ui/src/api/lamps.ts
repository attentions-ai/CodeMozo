import createClient from 'openapi-fetch';
import createQueryClient from 'openapi-react-query';
import type { paths } from './signal-schema';  // => import src/api/signal-schema.ts::paths

// A client of the contract of signal-api. The setting is named after that service.
const signalApi = createClient<paths>({ baseUrl: import.meta.env.VITE_SIGNAL_API_URL });  // => ref src/api/signal-schema.ts::paths
const signalQueries = createQueryClient(signalApi);  // => ref ::signalApi

// The path is the contract's, with the name of each part in braces.
export async function readLamp(lampId: number) {
  const { data } = await signalApi.GET('/lamps/{lampId}', { params: { path: { lampId } } });  // => ref ::signalApi; web signal-api:app/lamps.py::read_lamp
  return data;
}

// The service has this path, but not for this method.
export function sendLamp(lampId: number) {
  return signalApi.POST('/lamps/{lampId}', { params: { path: { lampId } } });  // ?? ref ::signalApi
}

// No code serves this operation, so its contract stands in for it.
export function readShelf(lampId: number) {
  return signalApi.GET('/shelf/{lampId}', { params: { path: { lampId } } });  // => ref ::signalApi; web signal-api:openapi.yaml::GET /shelf/{lampId}
}

export function useLamp(lampId: number) {
  return signalQueries.useQuery('get', '/lamps/{lampId}', { params: { path: { lampId } } });  // => ref ::signalQueries; web signal-api:app/lamps.py::read_lamp
}
