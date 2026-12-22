import axios from 'axios';

// The setting is named after the service, gangway-api.
export const api = axios.create({ baseURL: import.meta.env.VITE_GANGWAY_API_URL });

// The slipways' service answers with Flask.
export const slipways = axios.create({ baseURL: import.meta.env.VITE_SLIPWAY_API_URL });

export async function loadGangway(id) {
  const res = await api.get(`/gangways/${id}`);  // => ref ::api; web gangway-api:app/main.py::read_gangway
  return res.data;
}
