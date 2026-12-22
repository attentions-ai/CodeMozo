"use strict";

const map = new CodeMap(JSON.parse(document.getElementById("data").textContent));
const { symbols, links, files, repos, unclear } = map;
const main = document.getElementById("main");
const search = document.getElementById("search");
const found = document.getElementById("found");
const tests = document.getElementById("tests");

/** Rows that a list shows before somebody asks for more */
const FIRST = 12;
/** Rows that are open when a page is shown */
const OPEN = 30;
const LIKELY = "One step depends on something the code states but does not guarantee, such as a type hint or an address.";

/** Makes an element. Text from the map only ever goes in as text. */
function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) el.addEventListener(name.slice(2), value);
    else el.setAttribute(name, value === true ? "" : value);
  }
  el.append(...children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false));
  return el;
}

/** A name or a path that breaks after a dot, a slash or an underscore when it is too long for its line */
const code = (text) => text.split(/(?<=[./_])(?=[^./_])/).flatMap((part, i) => (i === 0 ? [part] : [h("wbr"), part]));

const many = (count, one, more = `${one}s`) => `${count.toLocaleString("en")} ${count === 1 ? one : more}`;
const shown = (symbol) => tests.checked || !map.isTest(symbol);

// ---------- addresses ----------

const fileName = (f) => `${repos[files.repo[f]]}/${files.path[f]}`;
const fileIds = new Map(files.path.map((_, f) => [fileName(f), f]));

function address({ repo, symbol, breaks }) {
  let text = repo === undefined ? "" : repos[repo];
  if (symbol !== undefined) {
    const name = symbols.name[symbol];
    const file = map.fileOf(symbol);
    text = fileName(file);
    if (name !== "") {
      // The same name can be written twice in one file. Then the line says which.
      const same = map.inFile[file].filter((s) => symbols.name[s] === name).length > 1;
      text += `::${name}${same ? `:${symbols.line[symbol]}` : ""}`;
    }
  }
  const safe = text.split("/").map((part) => encodeURIComponent(part).replaceAll("%3A", ":")).join("/");
  const options = [breaks && "breaks", tests.checked && "tests"].filter(Boolean);
  return `#${safe}${options.length > 0 ? `?${options.join("&")}` : ""}`;
}

function parse(hash) {
  const [path, options = ""] = hash.replace(/^#/, "").split("?");
  let text;
  try {
    text = decodeURIComponent(path);
  } catch {
    return { wrong: path };
  }
  const on = options.split("&");
  const at = { breaks: on.includes("breaks"), tests: on.includes("tests") };
  if (text === "") return at;
  const repo = repos.indexOf(text);
  if (repo >= 0) return { ...at, repo };
  const [place, name = ""] = text.split("::");
  const inside = map.inFile[fileIds.get(place)] ?? [];
  const symbol = inside.find((s) => symbols.name[s] === name || `${symbols.name[s]}:${symbols.line[s]}` === name);
  return symbol === undefined ? { ...at, wrong: text } : { ...at, symbol };
}

// ---------- words ----------

const PASSIVE = {
  import: "imported", call: "called", ref: "used", inherits: "built on", overrides: "replaced", web: "called over the web",
  relation: "named as a related table", table: "used as a table", column: "used as a column", contract: "served",
  runs: "started by a command", queue: "sent work through a queue", package: "asked for as a package",
};

function active(kind, what) {
  switch (kind) {
    case "import": return ["imports ", ...what];
    case "call": return ["calls ", ...what];
    case "field": return ["uses the field ", ...what];
    case "inherits": return ["is built on ", ...what];
    case "overrides": return ["replaces ", ...what];
    case "web": return ["calls ", ...what, " over the web"];
    case "relation": return ["is a table that belongs with ", ...what];
    case "table": return ["uses the table ", ...what];
    case "column": return ["uses the column ", ...what];
    case "contract": return ["serves ", ...what];
    case "runs": return ["starts ", ...what];
    case "queue": return ["sends work to ", ...what, " through a queue"];
    case "package": return ["asks for the package ", ...what];
    default: return ["uses ", ...what];
  }
}

/** `a, b and 3 more` */
function listed(names) {
  const unique = [...new Set(names)];
  const rest = unique.length - 3;
  const out = unique.slice(0, 3).flatMap((name, i) => [i === 0 ? "" : ", ", h("span", { class: "name" }, code(name))]);
  return rest > 0 ? [...out, ` and ${rest} more`] : out;
}

const title = (symbol) => symbols.name[symbol] || files.path[map.fileOf(symbol)].split("/").pop();
const user = (symbol) => symbols.name[symbol] || `top of ${title(symbol)}`;

const symbolLink = (symbol, text = title(symbol), breaks = false) =>
  h("a", { class: "name", href: address({ symbol, breaks }) }, code(text));

const isLikely = () => h("span", { class: "sure", title: LIKELY }, "(likely)");

/** A file and line. A click copies it, because a page cannot open an editor. */
function place(file, line, more = 0) {
  const text = `${files.path[file]}:${line}`;
  const copy = async () => {
    const full = `${repos[files.repo[file]]}/${text}`;
    try {
      await navigator.clipboard.writeText(full);
      document.getElementById("said").textContent = `Copied ${full}`;
      button.title = "Copied";
    } catch {
      getSelection().selectAllChildren(button);
    }
  };
  const rest = more > 0 ? ` and ${many(more, "more line")}` : "";
  const button = h("button", { class: "place", type: "button", title: "Copy this place", onclick: copy }, code(text), rest);
  return button;
}

// ---------- why a link is there ----------

/** The proof of one use */
function proof({ link, uses, parent }) {
  const steps = map.steps(link);
  if (parent >= 0) {
    const at = (s, reason) => ({ file: map.fileOf(s), line: symbols.line[s], reason });
    steps.push(at(parent, "the method in the parent class"), at(uses, "this one replaces it"));
  }
  const repo = map.repoOf(links.from[link]);
  return h("ol", { class: "way" }, steps.map((s) => {
    const other = files.repo[s.file] === repo ? "" : `, in ${map.shortNames[files.repo[s.file]]}`;
    return h("li", null, `${s.reason}${other}`, h("br"), place(s.file, s.line));
  }));
}

/** The way that a change travels, from the thing that changes to the place that it reaches */
function travel(way) {
  const steps = [...way].reverse();
  const start = h("li", null, "Change ", symbolLink(steps[0].uses));
  return h("ol", { class: "way" }, start, steps.map((step) => {
    const from = links.from[step.link];
    const words = step.parent >= 0 ? ["uses it through its parent class"] : active(links.kind[step.link], ["it"]);
    return h("li", null, symbolLink(from, user(from)), " ", words, map.isLikely(step) ? [" ", isLikely()] : "",
      h("br"), `${map.shortNames[map.repoOf(from)]} `, place(map.fileOf(from), links.line[step.link]));
  }));
}

/** Opens something only when somebody asks for it */
function why(make, text = "Why") {
  const box = h("details", { class: "why" }, h("summary", null, text));
  box.addEventListener("toggle", () => box.append(...make()), { once: true });
  return box;
}

// ---------- lines between columns ----------

let lines = [];

/** A line from one element to another one. When `to` is hidden, the line is not drawn. */
function join(from, to, look) {
  lines.push({ from, to, ...look });
}

const isSeen = (el) => el.getClientRects().length > 0;
/** The element, or the closed group that hides it */
const seenAs = (el) => (isSeen(el) ? el : el.closest(".group")?.firstElementChild ?? el);

function draw() {
  const svg = main.querySelector(".stage > svg");
  if (!svg || !isSeen(svg)) return;
  const base = svg.getBoundingClientRect();
  const box = (el) => {
    const r = el.getBoundingClientRect();
    const middle = r.top + Math.min(r.height / 2, 19) - base.top;
    return { left: r.left - base.left, right: r.right - base.left, y: middle };
  };
  const drawn = new Set();
  const paths = [];
  for (const line of lines) {
    line.path = null;
    if (line.closed && line.closed.open) continue;
    const from = typeof line.from === "function" ? line.from() : line.from;
    if (!from || !isSeen(line.to) || !isSeen(seenAs(from))) continue;
    line.seen = { from: seenAs(from), to: line.to };
    const [a, b] = [box(line.seen.from), box(line.to)];
    let path;
    let turns = "";
    const tip = line.look.includes("web") ? "url(#tip-web)" : "url(#tip)";
    if (b.left > a.right) {
      const bend = (b.left - a.right) / 2;
      path = `M${a.right} ${a.y}C${a.right + bend} ${a.y} ${b.left - bend} ${b.y} ${b.left} ${b.y}`;
    } else if (b.right < a.left) {
      // Back to the left: the only kind of line that needs an arrow between columns.
      const bend = (a.left - b.right) / 2;
      path = `M${a.left} ${a.y + 8}C${a.left - bend} ${a.y + 8} ${b.right + bend} ${b.y + 8} ${b.right + 5} ${b.y + 8}`;
      turns = tip;
    } else {
      // In the same column the line goes around, and an arrow says which way.
      const out = 22 + Math.min(58, Math.abs(a.y - b.y) / 7);
      path = `M${a.right} ${a.y}C${a.right + out} ${a.y} ${b.right + out} ${b.y} ${b.right + 5} ${b.y}`;
      turns = tip;
    }
    if (drawn.has(path + line.look)) continue;
    drawn.add(path + line.look);
    const el = document.createElementNS(svg.namespaceURI, "path");
    el.setAttribute("d", path);
    el.setAttribute("class", `edge ${line.look}`);
    if (line.width) el.style.setProperty("--width", line.width);
    if (turns) el.setAttribute("marker-end", turns);
    line.path = el;
    paths.push(el);
  }
  svg.querySelector("g").replaceChildren(...paths);
}

function stage(look, ...columns) {
  const template = document.createElement("template");
  const tip = (id, look) => `<marker id="${id}" viewBox="0 0 8 8" refX="5" refY="4" markerWidth="8" markerHeight="8"
    markerUnits="userSpaceOnUse" orient="auto"><path class="tip ${look}" d="M0 0L8 4L0 8z"/></marker>`;
  template.innerHTML = `<svg aria-hidden="true"><defs>${tip("tip", "")}${tip("tip-web", "web")}</defs><g></g></svg>`;
  const el = h("div", { class: `stage ${look}` }, template.content, columns);
  el.addEventListener("toggle", draw, true);
  const point = (e) => light(el, e.target.closest?.(".node, .row, .group > summary"));
  for (const name of ["pointerover", "focusin"]) el.addEventListener(name, point);
  for (const name of ["pointerleave", "focusout"]) el.addEventListener(name, () => light(el, null));
  return el;
}

/** Shows only the lines of one thing, and the way back to what changes. */
function light(stage, here) {
  const own = new Set();
  const follow = (to) => {
    for (const line of lines) {
      if (line.path && line.seen.to === to && !own.has(line)) {
        own.add(line);
        follow(line.seen.from);
      }
    }
  };
  if (here) {
    // On the map of all repositories only the next ones count, or everything would light up.
    if (here.matches(".node")) lines.forEach((line) => line.path && line.seen.to === here && own.add(line));
    else follow(here);
    lines.forEach((line) => line.path && line.seen.from === here && own.add(line));
  }
  stage.classList.toggle("focus", own.size > 0);
  stage.querySelectorAll(".node").forEach((node) => node.classList.remove("on", "here"));
  here?.classList.add("on", "here");
  for (const line of lines) {
    line.path?.classList.toggle("on", own.has(line));
    if (own.has(line)) [line.seen.from, line.seen.to].forEach((el) => el.classList.add("on"));
  }
}

const key = (...extra) => h("p", { class: "key" },
  h("span", null, h("i"), "uses its code"), h("span", null, h("i", { class: "web" }), "calls it over the web"), extra);

// ---------- lists ----------

/** Shows the first rows, and the others when somebody asks */
function list(rows, make, most = FIRST) {
  const ul = h("ul");
  const box = h("div", null, ul);
  let next = 0;
  const show = (count) => {
    ul.append(...rows.slice(next, next + count).map(make));
    next += count;
    box.querySelector(".more")?.remove();
    const rest = rows.length - next;
    if (rest > 0) box.append(h("button", { class: "more", type: "button", onclick: () => (show(100), draw()) }, `Show ${rest > 100 ? "100 of " : ""}${rest.toLocaleString("en")} more`));
  };
  // Leaving out one or two rows saves nothing.
  show(rows.length <= most + 2 ? rows.length : most);
  return box;
}

/** One group for each repository. `rows` are `{symbol, ...}`, and `line` says how to join a closed group. */
function groups(rows, own, make, line) {
  const byRepo = new Map();
  for (const row of rows) {
    const repo = map.repoOf(row.symbol);
    if (!byRepo.has(repo)) byRepo.set(repo, []);
    byRepo.get(repo).push(row);
  }
  // Other repositories first: what they do is the hardest to know.
  const sorted = [...byRepo].sort(([a, x], [b, y]) => (a === own) - (b === own) || y.length - x.length || a - b);
  let left = OPEN;
  return sorted.map(([repo, all]) => {
    const size = Math.min(all.length, FIRST);
    const open = size <= left || left === OPEN;
    if (open) left -= size;
    const box = h("details", { class: "group" },
      h("summary", { title: repos[repo] }, map.shortNames[repo], h("span", { class: "count" }, all.length.toLocaleString("en"))));
    const fill = () => box.append(list(all, make));
    if (open) {
      fill();
      box.open = true;
    } else {
      box.addEventListener("toggle", fill, { once: true });
    }
    line(box, all);
    return box;
  });
}

/** Uses of the same thing in one row */
function merged(uses, by) {
  const rows = new Map();
  for (const use of uses) {
    const symbol = by(use);
    if (!rows.has(symbol)) rows.set(symbol, { symbol, uses: [] });
    rows.get(symbol).uses.push(use);
  }
  return [...rows.values()];
}

const look = (uses) =>
  [uses.some((u) => links.kind[u.link] === "web") ? "web" : "", uses.every((u) => map.isLikely(u)) ? "likely" : ""].join(" ");

/** `calls Ship.sail and uses Ship`, with one part for each kind of use */
function said(uses, isOne) {
  const kinds = new Map();
  for (const use of uses) {
    const kind = use.parent >= 0 ? "parent" : links.kind[use.link];
    kinds.set(kind, [...(kinds.get(kind) ?? []), use.uses]);
  }
  return [...kinds].flatMap(([kind, all], i) => {
    // A new object is a use of the class. Its constructor says nothing more.
    const names = all.filter((s) => !title(s).endsWith(".__init__") || !all.includes(symbols.parent[s])).map(title);
    const what = isOne ? ["it"] : listed(names);
    const words = kind === "parent" ? ["uses ", ...what, " through its parent class"] : active(kind, what);
    return [i === 0 ? "" : ", ", ...words];
  });
}

/** Someone who uses it */
function userRow({ symbol, uses }, isOne) {
  const at = [...new Set(uses.map((u) => links.line[u.link]))].sort((a, b) => a - b);
  return h("li", { class: "row" }, symbolLink(symbol, user(symbol)),
    h("p", null, said(uses, isOne), uses.every((u) => map.isLikely(u)) ? [" ", isLikely()] : ""),
    place(map.fileOf(symbol), at[0], at.length - 1), why(() => uses.slice(0, 20).map(proof)));
}

/** Something that it uses */
function usedRow({ symbol, uses }, isOne) {
  const kinds = [...new Set(uses.map((u) => PASSIVE[links.kind[u.link]]))].join(", ");
  const by = isOne ? "" : [" by ", ...listed(uses.map((u) => user(links.from[u.link])))];
  return h("li", { class: "row" }, symbolLink(symbol),
    h("p", null, kinds, by, uses.every((u) => map.isLikely(u)) ? [" ", isLikely()] : ""),
    place(map.fileOf(symbol), symbols.line[symbol]), why(() => uses.slice(0, 20).map(proof)));
}

function column(heading, text, look, ...children) {
  const empty = children.flat(Infinity).length === 0 ? h("p", { class: "empty" }, "Nothing that was read.") : "";
  return h("div", { class: `column ${look}` }, h("h2", null, heading), h("p", null, text), children, empty);
}

/** A number, with a bar that lets the eye find the most used ones */
function usedCount(count, most) {
  return h("span", { class: "used", title: `Used in ${many(count, "other place")}` },
    h("b", null, count.toLocaleString("en")),
    h("i", { style: `transform:scaleX(${most > 0 ? Math.sqrt(count / most) : 0})` }));
}

// ---------- level 1: all repositories ----------

function home() {
  const pairs = map.pairs(tests.checked);
  const shared = new Set(pairs.filter((p) => p.code.length > 0).map((p) => p.used));
  const called = new Set(pairs.filter((p) => p.web.length + p.through.length > 0 && !shared.has(p.used)).map((p) => p.used));
  const linked = new Set(pairs.flatMap((p) => [p.user, p.used]));
  const only = [...linked].filter((r) => !shared.has(r) && !called.has(r));
  const alone = repos.map((_, r) => r).filter((r) => !linked.has(r));

  const reached = new Set(pairs.filter((p) => p.through.length > 0).map((p) => p.used));
  const edges = [];
  for (const p of pairs) {
    if (p.code.length > 0) edges.push({ from: p.used, to: p.user, look: "", count: p.code.length });
    // A call that a shared package makes for others is drawn to them, not to the package.
    const web = p.through.length + (shared.has(p.user) && reached.has(p.used) ? 0 : p.web.length);
    if (web > 0) edges.push({ from: p.used, to: p.user, look: "web", count: web });
  }

  // Puts repositories that belong together at the same height, so that fewer lines cross.
  const columns = [[...shared], [...called], only].filter((c) => c.length > 0);
  const height = new Map();
  const number = () => columns.forEach((c) => c.forEach((r, i) => height.set(r, (i + 0.5) / c.length)));
  number();
  for (let round = 0; round < 12; round++) {
    const want = new Map();
    for (const c of columns) {
      for (const r of c) {
        const near = edges.filter((e) => e.from === r || e.to === r).map((e) => height.get(e.from === r ? e.to : e.from));
        want.set(r, near.reduce((a, b) => a + b, height.get(r)) / (near.length + 1));
      }
      c.sort((a, b) => want.get(a) - want.get(b));
    }
    number();
  }

  const nodes = new Map();
  const node = (r) => {
    const users = new Set(edges.filter((e) => e.from === r).map((e) => e.to)).size;
    const uses = new Set(edges.filter((e) => e.to === r).map((e) => e.from)).size;
    const count = users > 0 ? `used by ${users}` : uses > 0 ? `uses ${uses}` : "";
    const el = h("a", { class: "node", href: address({ repo: r }), title: repos[r] },
      h("span", { class: "name" }, map.shortNames[r]), h("span", { class: "count" }, count));
    nodes.set(r, el);
    return el;
  };
  const texts = new Map([
    [columns.find((c) => shared.has(c[0])), ["Shared code", "Other repositories import it."]],
    [columns.find((c) => called.has(c[0])), ["Services", "Other repositories call them over the web."]],
    [only, ["Only use others", "No other repository uses them."]],
  ]);
  const boxes = columns.map((c) => column(...texts.get(c), "", h("div", { class: "nodes" }, c.map(node))));
  const el = stage(["", "one", "two", "three"][columns.length], ...boxes);
  // Lines inside the last column need room on their right.
  el.classList.toggle("room", edges.some((e) => columns.at(-1).includes(e.from) && columns.at(-1).includes(e.to)));
  for (const { from, to, look, count } of edges) {
    // Nearly everybody uses the shared code, so those lines stay faint until somebody points at them.
    join(nodes.get(from), nodes.get(to), look === "web" ? { look, width: 1 + Math.min(3, Math.log10(count)) } : { look: "faint" });
  }

  const intro = h("div", { class: "intro" }, h("h1", { tabindex: "-1" }, many(repos.length, "repository", "repositories")),
    h("p", null, "A change travels from left to right: a repository can break the ones that its lines go to."), key());
  const rest = alone.length === 0 ? "" : h("section", { class: "alone" }, h("h2", null, "On their own"),
    h("p", null, "No link with another repository was found."), h("div", { class: "nodes" }, alone.map(node)));
  return [intro, columns.length > 0 ? el : "", rest];
}

// ---------- level 2: one repository ----------

/** Another repository, with every use between the two */
function pairRow(pair, other, card, isUser, forOthers) {
  const one = (link) => [{ link, uses: links.to[link], parent: -1, after: null }];
  const all = [...pair.through, ...pair.web.map(one), ...pair.code.map(one)];
  const middle = new Set(pair.through.flatMap((way) => way.slice(1).map((s) => map.repoOf(links.from[s.link]))));
  const texts = [
    pair.web.length > 0 && `${many(pair.web.length, "call")} over the web${forOthers ? ", made for the repositories that use it" : ""}`,
    pair.through.length > 0 && `${many(pair.through.length, "use")} over the web through ${[...middle].map((r) => map.shortNames[r]).join(", ")}`,
    pair.code.length > 0 && `${many(pair.code.length, "use")} of ${isUser ? "this" : "its"} code`,
  ].filter(Boolean);
  const wayRow = (way) => {
    const [from, to] = [links.from[way[0].link], links.to[way.at(-1).link]];
    return h("li", { class: "row" }, symbolLink(from, user(from)),
      h("p", null, active(links.kind[way.at(-1).link], [symbolLink(to)]), way.some((s) => map.isLikely(s)) ? [" ", isLikely()] : ""),
      place(map.fileOf(from), links.line[way[0].link]), why(() => [way.length === 1 ? proof(way[0]) : travel(way)]));
  };
  const el = h("li", { class: "row" }, h("a", { class: "name", href: address({ repo: other }), title: repos[other] }, map.shortNames[other]),
    texts.map((t) => h("p", null, t)), why(() => [list(all, wayRow)], "Show them"));
  const look = pair.web.length + pair.through.length > 0 ? "web" : "";
  if (isUser) join(card, el, { look });
  else join(el, card, { look });
  return el;
}

function repoPage(repo) {
  const pairs = map.pairs(tests.checked);
  const weight = (p) => p.web.length + p.through.length + p.code.length;
  const of = (side) => pairs.filter((p) => p[side] === repo).sort((a, b) => weight(b) - weight(a));
  const own = map.filesOf[repo].filter((f) => tests.checked || !files.test[f]);
  const used = new Map(own.map((f) => {
    const users = map.inFile[f].flatMap((s) => map.into[s].map((l) => links.from[l]));
    return [f, new Set(users.filter((s) => map.fileOf(s) !== f && shown(s))).size];
  }));
  const most = Math.max(0, ...used.values());
  const folders = new Map();
  for (const f of own) {
    const folder = files.path[f].split("/").slice(0, -1).join("/");
    folders.set(folder, [...(folders.get(folder) ?? []), f]);
  }
  let left = 40;
  const tree = [...folders].sort(([a], [b]) => (a < b ? -1 : 1)).map(([folder, all]) => {
    const open = all.length <= left;
    if (open) left -= all.length;
    const row = (f) => {
      const module = map.moduleOf[f];
      // A list of services is only part of a proof, so there is nothing to open.
      const name = module === undefined ? h("span", { class: "name" }, code(files.path[f].split("/").pop())) : symbolLink(module);
      return h("li", null, name, usedCount(used.get(f), most));
    };
    return h("details", { class: "folder", open }, h("summary", null, h("span", { class: "name" }, folder || "top folder"),
      h("span", { class: "count" }, many(all.length, "file"))), h("ul", { class: "inside" }, all.map(row)));
  });
  const hidden = map.filesOf[repo].length - own.length;
  const card = h("article", { class: "card" },
    h("header", null, h("h1", { tabindex: "-1" }, map.shortNames[repo]),
      h("p", null, `Repository with ${many(own.length, "file")}`, hidden > 0 ? ` and ${many(hidden, "test file")} not shown` : "")),
    h("section", null, h("h2", null, "Files, and how many other places use them"), tree));
  const asked = map.questions.filter((q) => q.repo === repo);
  const question = (q) => h("li", { class: "row" }, h("span", { class: "name" }, q.name),
    h("p", null, `${many(q.uses, "call")} ${q.uses === 1 ? "uses" : "use"} it. `, q.choices.length > 0 ? ["May be ", h("code", null, q.choices[0])] : "Nothing that was read fits."));
  const questions = asked.length === 0 ? [] : [h("h2", null, "Addresses that are not in the code"),
    h("p", null, "If you know where they go, run ", h("code", null, "codezen ask"), "."), h("ul", null, asked.map(question))];
  // A shared package that calls this service, with others that call it through the package
  const helps = (p) => pairs.some((q) => q.used === p.used && q.through.some((way) => way.slice(1).some((s) => map.repoOf(links.from[s.link]) === p.user)));
  const side = (all, isUser) => (all.length === 0 ? [h("p", { class: "empty" }, "No other repository that was read.")]
    : [h("ul", null, all.map((p) => pairRow(p, isUser ? p.user : p.used, card, isUser, p.web.length > 0 && helps(p))))]);
  return [h("div", { class: "intro" }, key()), stage("three",
    column("It uses", "A change there can reach this repository.", "", side(of("user"), false), questions),
    h("div", { class: "column middle" }, card),
    column("Used by", "A change here can reach these repositories.", "", side(of("used"), true)))];
}

// ---------- level 3: one file, class or function ----------

function cardOf(symbol, ...sections) {
  const kind = symbols.kind[symbol] === "module" ? "File" : symbols.kind[symbol].replace(/^./, (c) => c.toUpperCase());
  return h("article", { class: "card" }, h("header", null, h("h1", { tabindex: "-1" }, code(title(symbol))),
    h("p", null, `${kind} in ${map.shortNames[map.repoOf(symbol)]}`, h("br"), place(map.fileOf(symbol), symbols.line[symbol]))), sections);
}

function insideOf(symbol) {
  const isFile = symbols.kind[symbol] === "module";
  const rows = [];
  const usersOf = (s) => {
    const all = map.whole(s);
    return new Set([...all].flatMap((x) => map.into[x].map((l) => links.from[l])).filter((u) => !all.has(u) && shown(u))).size;
  };
  const add = (s, depth) => {
    rows.push({ s, depth, count: usersOf(s) });
    map.children[s].forEach((c) => add(c, depth + 1));
  };
  const top = isFile ? map.inFile[map.fileOf(symbol)].filter((s) => s !== symbol && !map.inFile[map.fileOf(symbol)].includes(symbols.parent[s]) || symbols.parent[s] === symbol) : map.children[symbol];
  top.forEach((s) => add(s, 0));
  if (rows.length === 0) return "";
  const most = Math.max(0, ...rows.map((r) => r.count));
  const row = ({ s, depth, count }) => h("li", { style: `padding-left:${depth * 18}px` },
    h("span", null, symbolLink(s, depth === 0 && isFile ? title(s) : lastName(symbols.name[s])), " ", h("span", { class: "kind" }, symbols.kind[s])), usedCount(count, most));
  const box = list(rows, row, 60);
  box.firstElementChild.className = "inside";
  return h("section", null, h("h2", null, "Inside it, and how many other places use it"), box);
}

function unclearRows(uses, heading, text) {
  const row = ({ symbol, use }) => h("li", { class: "row" }, symbolLink(symbol, user(symbol)),
    h("p", null, "uses ", h("span", { class: "name" }, unclear.name[use]), `: ${map.reasons[unclear.reason[use]]}`), place(map.fileOf(symbol), unclear.line[use]));
  const rows = uses.map((use) => ({ symbol: unclear.from[use], use }));
  return rows.length === 0 ? [] : [h("h2", null, heading), h("p", null, text), h("div", { class: "maybe" }, groups(rows, -1, row, () => {}))];
}

function connections(symbol) {
  const all = map.whole(symbol);
  const isOne = all.size === 1;
  const members = [...all];
  const own = map.repoOf(symbol);
  const use = (link) => ({ link, uses: links.to[link], parent: -1 });
  const into = members.flatMap((s) => map.into[s]).filter((l) => !all.has(links.from[l]) && shown(links.from[l])).map(use);
  const out = members.flatMap((s) => map.out[s]).filter((l) => !all.has(links.to[l])).map(use);
  const card = cardOf(symbol, insideOf(symbol));
  const used = groups(merged(out, (u) => links.to[u.link]), own, (row) => {
    const el = usedRow(row, isOne);
    join(el, card, { look: look(row.uses) });
    return el;
  }, (box, rows) => join(() => (box.open ? null : box.firstElementChild), card, { look: look(rows.flatMap((r) => r.uses)) }));
  const users = groups(merged(into, (u) => links.from[u.link]), own, (row) => {
    const el = userRow(row, isOne);
    join(card, el, { look: look(row.uses) });
    return el;
  }, (box, rows) => join(card, box.firstElementChild, { look: look(rows.flatMap((r) => r.uses)), closed: box }));
  const open = unclearRows(members.flatMap((s) => map.unclearFrom[s]), "Not settled", "It uses these too, but there is no proof of what they are.");
  return [h("div", { class: "intro" }, key(h("span", null, h("i", { class: "likely" }), "likely"))), stage("three",
    column("It uses", "A change there can reach it.", "", used.length > 0 ? used : [h("p", { class: "empty" }, "Nothing that was read.")], open),
    h("div", { class: "column middle" }, card),
    column("Used by", "A change in it can reach these.", "", users))];
}

// ---------- what breaks ----------

function breaksPage(symbol) {
  const { direct, indirect, notProven } = map.breaks(symbol);
  const isOne = map.whole(symbol).size === 1;
  const own = map.repoOf(symbol);
  const from = (u) => links.from[u.link];
  const near = merged(direct.filter((u) => shown(from(u))), from);
  const far = indirect.filter((i) => shown(from(i.way[0]))).map((i) => ({ symbol: from(i.way[0]), ...i }));
  const maybe = notProven.filter((use) => shown(unclear.from[use]));
  const reached = new Set([...direct.map(from), ...indirect.map((i) => from(i.way[0]))]);
  const inTests = [...reached].filter((s) => map.isTest(s) && symbols.name[s] !== "").length;

  const total = (look, count, text) => h("div", null, h("i", { class: look }), h("dt", null, text), h("dd", null, count.toLocaleString("en")));
  const card = cardOf(symbol, h("section", null, h("dl", { class: "totals" },
    total("direct", near.length, "can break"), total("indirect", far.length, "may behave differently"),
    total("maybe", maybe.length, "not proven"), total("tests", inTests, `${inTests === 1 ? "test reaches" : "tests reach"} it, ${tests.checked ? "shown here too" : "not shown"}`))));

  // Each place of the last column is joined to the direct use that it comes through.
  const nearRows = new Map();
  const nearGroups = new Map();
  const direction = (far) => {
    const through = from(far.way.at(-1));
    return () => nearRows.get(through) ?? nearGroups.get(map.repoOf(through)) ?? card;
  };
  const first = groups(near, own, (row) => {
    const el = userRow(row, isOne);
    nearRows.set(row.symbol, el);
    join(card, el, { look: `direct ${look(row.uses).includes("likely") ? "likely" : ""}` });
    return el;
  }, (box, rows) => {
    nearGroups.set(map.repoOf(rows[0].symbol), box.firstElementChild);
    join(card, box.firstElementChild, { look: "direct", closed: box });
  });
  const second = groups(far, own, (row) => {
    const { way } = row;
    const through = [...new Set(way.slice(1).map((s) => user(from(s))))];
    const el = h("li", { class: "row" }, symbolLink(row.symbol, user(row.symbol)),
      h("p", null, `${way.length} steps away, through `, listed(through), row.likely ? [" ", isLikely()] : ""),
      place(map.fileOf(row.symbol), links.line[way[0].link]), why(() => [travel(way)]));
    join(direction(row), el, { look: `indirect ${row.likely ? "likely" : ""}` });
    return el;
  }, (box, rows) => {
    const ways = new Map(rows.map((r) => [map.repoOf(from(r.way.at(-1))), r]));
    for (const row of ways.values()) join(direction(row), box.firstElementChild, { look: "indirect", closed: box });
  });
  return [stage("three breaks",
    h("div", { class: "column middle" }, card, unclearRows(maybe, "Not proven", "These may use it, so look at them yourself.")),
    column("Can break", "They use it, so a new name or new parameters can break them.", "direct", first),
    column("May behave differently", "They reach it through something else.", "indirect", second))];
}

// ---------- the page around it ----------

function around(at) {
  const { symbol } = at;
  const repo = symbol === undefined ? at.repo : map.repoOf(symbol);
  const crumbs = [h("a", { href: address({}) }, "All repositories")];
  if (repo !== undefined) crumbs.push(h("a", { href: address({ repo }), title: repos[repo] }, map.shortNames[repo]));
  if (symbol !== undefined) {
    const file = map.moduleOf[map.fileOf(symbol)];
    crumbs.push(h("a", { class: "crumb", href: address({ symbol: file }) }, code(files.path[map.fileOf(symbol)])));
    const way = [];
    for (let s = symbol; s >= 0 && s !== file; s = symbols.parent[s]) way.unshift(s);
    for (const s of way) crumbs.push(h("a", { class: "crumb", href: address({ symbol: s }) }, lastName(symbols.name[s])));
  }
  crumbs.at(-1).setAttribute("aria-current", "page");
  document.getElementById("crumbs").replaceChildren(...crumbs);
  const tab = (text, breaks) => h("a", { href: address({ symbol, breaks }), "aria-current": breaks === at.breaks && "page" }, text);
  document.getElementById("tabs").replaceChildren(...(symbol === undefined ? [] : [tab("Connections", false), tab("What breaks", true)]));
  const name = symbol !== undefined ? title(symbol) : repo !== undefined ? map.shortNames[repo] : "All repositories";
  document.title = `${at.breaks && symbol !== undefined ? "What breaks: " : ""}${name} - CodeZen`;
}

function show() {
  const at = parse(location.hash);
  tests.checked = Boolean(at.tests);
  lines = [];
  around(at);
  let page;
  if (at.wrong !== undefined) {
    page = [h("p", { class: "note" }, "Nothing in this map is named ", h("code", null, at.wrong), ". It may have a new name. Search for it, or start from ", h("a", { href: address({}) }, "all repositories"), ".")];
  } else if (at.symbol !== undefined) {
    page = at.breaks ? breaksPage(at.symbol) : connections(at.symbol);
  } else {
    page = at.repo === undefined ? home() : repoPage(at.repo);
  }
  main.replaceChildren(...page.filter((p) => p !== ""));
  draw();
}

/** What was clicked grows into the card of the next page, so that it is clear where you went. */
let clicked = null;
let isNewPlace = false;
main.addEventListener("click", (e) => {
  const link = e.target.closest("a[href^='#']");
  clicked = link?.closest(".row, .node") ?? link;
  isNewPlace = Boolean(link);
});

addEventListener("hashchange", () => {
  const [from, goesOn] = [clicked, isNewPlace];
  [clicked, isNewPlace] = [null, false];
  const go = () => {
    show();
    if (!goesOn) return;
    scrollTo(0, 0);
    main.querySelector("h1")?.focus({ preventScroll: true });
  };
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return go();
  if (from) {
    main.querySelector(".card")?.style.setProperty("view-transition-name", "none");
    from.style.setProperty("view-transition-name", "focus");
  }
  // When somebody is faster than the animation, it stops. The page itself is already there.
  document.startViewTransition(go).ready.catch(() => {});
});

tests.addEventListener("change", () => {
  location.hash = address(parse(location.hash));
});

// ---------- search ----------

let chosen = 0;

function choose(next) {
  const all = [...found.children];
  chosen = Math.max(0, Math.min(next, all.length - 1));
  all.forEach((el, i) => el.setAttribute("aria-selected", i === chosen));
  all[chosen]?.scrollIntoView({ block: "nearest" });
  search.setAttribute("aria-activedescendant", all[chosen]?.id ?? "");
}

function closeSearch() {
  found.hidden = true;
  search.setAttribute("aria-expanded", "false");
}

function lookFor() {
  const text = search.value;
  const all = map.search(text, 20);
  found.replaceChildren(...all.map(({ kind, id }, i) => {
    const isRepo = kind === "repo";
    const where = isRepo ? "repository" : `${symbols.kind[id] === "module" ? "file" : symbols.kind[id]} in ${map.shortNames[map.repoOf(id)]}, ${files.path[map.fileOf(id)]}`;
    const name = isRepo ? map.shortNames[id] : title(id);
    return h("a", { role: "option", id: `found-${i}`, tabindex: "-1", href: address(isRepo ? { repo: id } : { symbol: id, breaks: parse(location.hash).breaks }) },
      h("span", { class: "name" }, name), h("span", { class: "where" }, where));
  }));
  if (all.length === 0) found.append(h("p", { class: "note" }, "Nothing has this in its name."));
  found.hidden = text.trim() === "";
  search.setAttribute("aria-expanded", String(!found.hidden));
  choose(0);
}

search.addEventListener("input", lookFor);
search.addEventListener("focus", () => search.value && lookFor());
search.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") choose(chosen + 1);
  else if (e.key === "ArrowUp") choose(chosen - 1);
  else if (e.key === "Enter") found.children[chosen]?.click?.();
  else if (e.key === "Escape") closeSearch();
  else return;
  e.preventDefault();
});
found.addEventListener("click", (e) => {
  if (!e.target.closest("a")) return;
  closeSearch();
  search.value = "";
  isNewPlace = true;
});
document.addEventListener("pointerdown", (e) => e.target.closest(".search") || closeSearch());
addEventListener("keydown", (e) => {
  if (e.key !== "/" || e.target.closest("input")) return;
  e.preventDefault();
  search.focus();
});

new ResizeObserver(draw).observe(main);
show();
