import axios from 'axios';

// The setting is named after the service, manifest-api.
const manifestApi = axios.create({ baseURL: import.meta.env.VITE_MANIFEST_API_URL });

export interface Stamp {
  by: string;
}

export interface Manifest {
  manifestId: number;
  status: string;
  stamp: Stamp;  // => ref ::Stamp
  // The answer has no such field.
  seen?: boolean;
}

export interface Hold {
  holdId: number;
}

export async function getManifest(id: number): Promise<Manifest> {  // => ref ::Manifest
  const { data } = await manifestApi.get(`/manifests/${id}`);  // => ref ::manifestApi; web manifest-api:app/main.py::read_manifest
  return data;
}

export function listManifests() {
  return manifestApi.get<Manifest[]>('/manifests');  // => ref ::Manifest; ref ::manifestApi; web manifest-api:app/main.py::list_manifests
}

// A path alone goes to the address of the page, which the code does not say.
export async function getHold(id: number): Promise<Hold> {  // => ref ::Hold
  const res = await fetch(`/api/holds/${id}`, { method: 'GET' });  // ??
  return res.json();
}
