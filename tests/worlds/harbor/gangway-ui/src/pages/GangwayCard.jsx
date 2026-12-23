import { useEffect, useState } from 'react';
import { api, loadGangway, slipways } from '../api/client';  // => import src/api/client.js::api; import src/api/client.js::loadGangway; import src/api/client.js::slipways

// The page keeps the answer in a state that has no type, and reads its fields later.
export function GangwayCard({ id }) {
  const [gangway, setGangway] = useState(null);
  useEffect(() => {
    api.get(`/gangways/${id}`).then((res) => setGangway(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  }, [id]);
  if (!gangway) {
    return null;
  }
  const maker = gangway.rail.maker;  // => field gangway-api:app/main.py::GangwayOut.rail; field gangway-api:app/main.py::Rail.maker
  const widths = gangway.treads.map((tread) => tread.width);  // => field gangway-api:app/main.py::GangwayOut.treads; field gangway-api:app/main.py::Tread.width
  // One gangway has a length of its own.
  const long = gangway.length > 20;  // => field gangway-api:app/main.py::GangwayOut.length
  // The answer has no such field.
  const color = gangway.color;
  return <p title={maker}>{gangway.name} {gangway?.gangway_id} {widths} {long} {color}</p>;  // => field gangway-api:app/main.py::GangwayOut.name; field gangway-api:app/main.py::GangwayOut.gangway_id
}

// A list of answers, kept with `await`, and emptied again.
export function GangwayList() {
  const [gangways, setGangways] = useState([]);
  async function load() {
    const res = await fetch(`${import.meta.env.VITE_GANGWAY_API_URL}/gangways`);  // => web gangway-api:app/main.py::list_gangways
    const data = await res.json();
    setGangways(data || []);
  }
  useEffect(() => {
    load();  // => call ::GangwayList.load
    return () => setGangways([]);
  }, []);
  // The length of the list is no field of a gangway.
  const count = gangways.length;
  const first = gangways[0].name;  // => field gangway-api:app/main.py::GangwayOut.name
  const long = gangways.filter((g) => g.length > 20);  // => field gangway-api:app/main.py::GangwayOut.length
  for (const g of long) {
    console.log(g.rail.height_cm);  // => field gangway-api:app/main.py::GangwayOut.rail; field gangway-api:app/main.py::Rail.height_cm
  }
  // A field of the list itself is no field of a gangway.
  const odd = gangways.name;
  return <ul title={first}>{gangways.map((g) => <li key={g.gangway_id}>{g.name} {count} {odd}</li>)}</ul>;  // => field gangway-api:app/main.py::GangwayOut.gangway_id; field gangway-api:app/main.py::GangwayOut.name
}

// The answer comes through a function of the page's own code, and the setter is given to `then`.
export const GangwayName = ({ id }) => {
  const [gangway, setGangway] = useState();
  useEffect(() => {
    loadGangway(id).then(setGangway);  // => call src/api/client.js::loadGangway
  }, [id]);
  return <b>{gangway && gangway.name}</b>;  // => field gangway-api:app/main.py::GangwayOut.name
};

// The same state is set from two web calls, so nothing says which answer a read is of.
export function Shown({ id, watched }) {
  const [shown, setShown] = useState(null);
  useEffect(() => {
    if (watched) {
      api.get(`/gangways/${id}/watch`).then((res) => setShown(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_watch
    } else {
      api.get(`/gangways/${id}`).then((res) => setShown(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
    }
  }, [id, watched]);
  return <p>{shown.name}</p>;  // ??
}

function tidy(gangway) {
  return { ...gangway, name: gangway.name.trim() };
}

// The state is also set with something that is no answer.
export function Draft({ id }) {
  const [draft, setDraft] = useState(null);
  useEffect(() => {
    api.get(`/gangways/${id}`).then((res) => setDraft(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  }, [id]);
  const rename = (name) => setDraft({ ...draft, name });
  return <input value={draft.name} onChange={(e) => rename(e.target.value)} />;  // ?? call ::Draft.rename
}

// The setter is handed to other code, which can set anything.
export function Handed({ id, Editor }) {
  const [held, setHeld] = useState(null);
  useEffect(() => {
    api.get(`/gangways/${id}`).then((res) => setHeld(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  }, [id]);
  return <Editor value={held.name} onSave={setHeld} />;  // ??
}

// The answer passes through code that changes it, so the state holds no answer that CodeMozo can follow.
export function Tidied({ id }) {
  const [clean, setClean] = useState(null);
  useEffect(() => {
    api.get(`/gangways/${id}`).then((res) => setClean(tidy(res.data)));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway; call ::tidy
  }, [id]);
  return <p>{clean.name}</p>;
}

// A route that answers with a dict has no fields to link to.
export function Log({ id }) {
  const [log, setLog] = useState(null);
  useEffect(() => {
    api.get(`/gangways/${id}/log`).then((res) => setLog(res.data));  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_log
  }, [id]);
  return <pre>{log.lines}</pre>;
}

// A read of the answer itself, with no state between.
export async function nameOf(id) {
  const { data } = await api.get(`/gangways/${id}`);  // => ref src/api/client.js::api; web gangway-api:app/main.py::read_gangway
  return data.name;  // => field gangway-api:app/main.py::GangwayOut.name
}

// A route of Flask answers with the object that `jsonify` gets.
export function SlipDepth({ id }) {
  const [slip, setSlip] = useState(null);
  useEffect(() => {
    slipways.get(`/slips/${id}`).then(({ data }) => setSlip(data));  // => ref src/api/client.js::slipways; web slipway-api:app/slips.py::read_slip
  }, [id]);
  return <span>{slip.depth}</span>;  // => field slipway-api:app/models.py::SlipOut.depth
}
