import axios from 'axios';

// The setting is named after the service, manifest-api.
const manifestApi = axios.create({ baseURL: import.meta.env.VITE_MANIFEST_API_URL });

export interface Stamp {
  by: string;  // => field manifest-api:app/main.py::Stamp.by
}

export interface Manifest {
  manifestId: number;  // => field manifest-api:app/main.py::ManifestOut.manifest_id
  status: string;  // => field manifest-api:app/main.py::ManifestOut.status
  stamp: Stamp;  // => field manifest-api:app/main.py::ManifestOut.stamp; ref ::Stamp
  // The answer has no such field.
  seen?: boolean;
}

export interface Hold {
  holdId: number;  // ??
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

// A client made with a path alone sends to the address of the page too.
const pageApi = axios.create({ baseURL: '/api' });

export async function getHoldOfPage(id: number): Promise<Hold> {  // => ref ::Hold
  const { data } = await pageApi.get(`/holds/${id}`);  // ?? ref ::pageApi
  return data;
}

export interface Crew {
  captain: string;  // => field manifest-api:app/main.py::Crew.captain
}

// The function says what it reads the answer as only where it gives it back.
export async function getCrew(id: number) {
  const res = await manifestApi.get(`/manifests/${id}/crew`);  // => ref ::manifestApi; web manifest-api:app/main.py::read_crew
  return res.data as Crew;  // => ref ::Crew
}
