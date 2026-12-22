import { useState, useEffect } from 'react';
import { useQuery } from '@tanstack/react-query';
import { api, loadGangway } from '../api/client';  // => import src/api/client.js::api; import src/api/client.js::loadGangway

// The state says its type. The fields of that type are paired with those of the answer.
export interface Gangway {
  gangwayId: number;  // => field gangway-api:app/main.py::GangwayOut.gangway_id
  name: string;  // => field gangway-api:app/main.py::GangwayOut.name
  // The answer has no such field.
  open?: boolean;
}

// No state of this type is set from a web call.
export interface Berth {
  name: string;
}

export function GangwayPanel({ id }: { id: number }) {
  const [gangway, setGangway] = useState<Gangway | null>(null);  // => ref ::Gangway
  const [berth] = useState<Berth | null>(null);  // => ref ::Berth
  useEffect(() => {
    api.get(`/gangways/${id}`).then((res) => setGangway(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  }, [id]);
  return <h2 title={berth?.name}>{gangway?.name}</h2>;  // => field gangway-api:app/main.py::GangwayOut.name
}

// The answer that react-query keeps: `data` is what the function of the query gives back.
export function GangwayQuery({ id }: { id: number }) {
  const { data, isLoading } = useQuery({
    queryKey: ['gangway', id],
    queryFn: () => api.get(`/gangways/${id}`).then((res) => res.data),  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  });
  const named = useQuery({ queryKey: ['gangway-name', id], queryFn: () => loadGangway(id) });  // => call src/api/client.js::loadGangway
  if (isLoading) {
    return null;
  }
  return <h2 title={named.data?.name}>{data.rail.maker}</h2>;  // => field gangway-api:app/main.py::GangwayOut.name; field gangway-api:app/main.py::GangwayOut.rail; field gangway-api:app/main.py::Rail.maker
}
