// Compares the page with `codemozo breaks` for every symbol. tests/view.rs puts the page's own code, `data`
// and `answers` in front of this and runs it.

const say = typeof console === "undefined" ? print : console.log;
const map = new CodeMap(data);
const { symbols, links, files, repos, unclear } = map;
const where = (s) => [repos[map.repoOf(s)], files.path[map.fileOf(s)], symbols.name[s]].join("|");
const hop = (u) =>
  [where(links.from[u.link]), links.line[u.link], symbols.name[links.kind[u.link] === "web" ? links.to[u.link] : u.uses],
    links.kind[u.link], u.parent >= 0, map.isLikely(u)].join("|");
const wanted = (h) =>
  [h.repository, h.file, h.name, h.line, h.uses, h.how, h.through_parent, h.sureness === "likely"].join("|");
const same = (a, b) => JSON.stringify([...a].sort()) === JSON.stringify([...b].sort());

let wrong = 0;
let wrongTotals = 0;
answers.forEach((answer, s) => {
  const got = map.breaks(s);
  const direct = same(got.direct.map(hop), answer.direct.map(wanted));
  // The whole way has to be the same, not only the place at its end.
  const indirect = same(
    got.indirect.map((i) => `${i.likely}>${i.way.map(hop).join(">")}`),
    answer.indirect.map((i) => `${i.sureness === "likely"}>${i.through.map(wanted).join(">")}`),
  );
  const notProven = same(
    got.notProven.map((u) => [where(unclear.from[u]), unclear.line[u], unclear.name[u], map.reasons[unclear.reason[u]]].join("|")),
    answer.not_proven.map((n) => [n.repository, n.file, n.name, n.line, n.text, n.reason].join("|")),
  );
  // The numbers at the top of the answer, counted from what `codemozo breaks` gave
  const total = map.totals(got);
  const inCode = (list, at) => list.filter((x) => !at(x).is_test);
  const repos = (list, at) => new Set(list.map((x) => at(x).repository)).size;
  const uses = inCode(answer.direct, (d) => d);
  const places = inCode(answer.indirect, (i) => i);
  const tests = new Map();
  const test = (p, isDirect) => {
    const key = [p.repository, p.file, p.name].join("|");
    if (p.is_test && p.name !== "" && !tests.has(key)) tests.set(key, isDirect);
  };
  answer.direct.forEach((d) => test(d, true));
  answer.indirect.forEach((i) => test(i, false));
  const testsDirect = [...tests.values()].filter(Boolean).length;
  const want = [uses.length, repos(uses, (d) => d), uses.filter((d) => d.sureness === "likely").length, places.length,
    repos(places, (i) => i), places.filter((i) => i.sureness === "likely").length, testsDirect, tests.size - testsDirect, answer.not_proven.length];
  const have = [total.uses, total.useRepos, total.likelyUses, total.places, total.placeRepos, total.likelyPlaces,
    total.testsDirect, total.testsIndirect, total.notProven];
  if (want.join() !== have.join()) {
    wrongTotals += 1;
    say(`totals: ${where(s)} wanted ${want} got ${have}`);
  }
  if (direct && indirect && notProven) return;
  wrong += 1;
  say(`different: ${where(s)} direct ${direct} indirect ${indirect} not proven ${notProven}`);
});

const pairs = map.pairs(false).map((p) =>
  `${repos[p.user]}>${repos[p.used]} ${[...Object.keys(p.by).sort(), ...(p.through.length > 0 ? ["through"] : [])].join(" ")}`);
say(`pairs: ${pairs.sort().join(", ")}`);
say(`kinds without a family: ${linkKinds.filter((k) => !FAMILIES.includes(FAMILY_OF[k])).join(" ") || "none"}`);
say(`families between repositories: ${[...new Set(map.pairs(false).flatMap((p) => Object.keys(p.by)))].sort().join(" ")}`);
const first = (text) => map.search(text, 1).map((f) =>
  (f.kind === "symbol" ? where(f.id) : f.kind === "repo" ? `repo|${repos[f.id]}` : [f.kind, repos[files.repo[f.id]], files.path[f.id]].join("|")));
say(`search: ${map.search("berthservice.get", 3).map((f) => where(f.id)).join(", ")}`);
say(`empty file: ${map.search("services.yaml", 3).length}`);
say(`file that is not code: ${first("docker-compose.yml")}`);
for (const [kind, name] of [["setting", "TIDE_NAME"], ["operation", "GET /berth/free"], ["package", "latch-kit 1.4"], ["repository", "latch-kit"], ["table", "fog_signal"]]) {
  say(`${kind} ${name}: ${first(name)}`);
}
say(`wrong totals ${wrongTotals}`);
say(`compared ${answers.length}, different ${wrong}`);
