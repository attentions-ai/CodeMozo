// Compares the page with `codezen breaks` for every symbol. tests/view.rs puts the page's own code, `data`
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
  if (direct && indirect && notProven) return;
  wrong += 1;
  say(`different: ${where(s)} direct ${direct} indirect ${indirect} not proven ${notProven}`);
});

const pairs = map.pairs(false).map((p) => `${repos[p.user]} ${repos[p.used]} ${p.code.length > 0} ${p.web.length > 0} ${p.through.length > 0}`);
say(`pairs: ${pairs.sort().join(", ")}`);
say(`search: ${map.search("berthservice.get", 3).map((f) => where(f.id)).join(", ")}`);
say(`not code: ${map.search("services.yaml", 3).length}`);
say(`compared ${answers.length}, different ${wrong}`);
