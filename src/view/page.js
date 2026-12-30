const main = document.getElementById("main");
const packed = document.getElementById("data");
const data = await unpack(packed.textContent).catch((problem) => {
  if (typeof DecompressionStream === "function") main.firstElementChild.textContent = "This browser could not open the map. It may be too large for it, or the file is not whole.";
  throw problem;
});
packed.remove();
const map = new CodeMap(data);
const { symbols, links, files, repos, unclear } = map;
const search = document.getElementById("search");
const found = document.getElementById("found");
const tests = document.getElementById("tests");

/** Rows that a list shows before somebody asks for more */
const FIRST = 12;
/** Rows that are open when a page is shown */
const OPEN = 30;
const LIKELY = "Likely means that one step of the proof depends on something the code states but does not guarantee, such as a type hint or an address.";
const SVG = "http://www.w3.org/2000/svg";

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

/** Makes a part of a drawing */
function svg(tag, props, ...children) {
  const el = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(props ?? {})) el.setAttribute(name, value);
  el.append(...children);
  return el;
}

/** A name or a path that breaks after a dot, a slash or an underscore when it is too long for its line */
const code = (text) => text.split(/(?<=[./_])(?=[^./_])/).flatMap((part, i) => (i === 0 ? [part] : [h("wbr"), part]));

const many = (count, one, more = `${one}s`) => `${count.toLocaleString("en")} ${count === 1 ? one : more}`;
const shown = (symbol) => tests.checked || !map.isTest(symbol);

// ---------- addresses ----------

const fileName = (f) => `${repos[files.repo[f]]}/${files.path[f]}`;
const fileIds = new Map(files.path.map((_, f) => [fileName(f), f]));

function address({ repo, file, symbol, links: isLinks, architecture, compose, start }) {
  if (architecture) return `#?${tabAddress({ compose, start })}${tests.checked ? "&tests" : ""}`;
  let text = repo === undefined ? "" : repos[repo];
  if (file !== undefined) text = fileName(file);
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
  const options = [isLinks && "links", tests.checked && "tests"].filter(Boolean);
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
  const at = { links: on.includes("links"), tests: on.includes("tests") };
  if (text === "") return on.includes("architecture") ? { ...at, architecture: true, ...tabOptions(on) } : at;
  const repo = repos.indexOf(text);
  if (repo >= 0) return { ...at, repo };
  const cut = text.indexOf("::");
  const [place, name] = cut < 0 ? [text, ""] : [text.slice(0, cut), text.slice(cut + 2)];
  const file = fileIds.get(place);
  const inside = map.inFile[file] ?? [];
  const symbol = inside.find((s) => symbols.name[s] === name || `${symbols.name[s]}:${symbols.line[s]}` === name);
  if (symbol !== undefined) return { ...at, symbol };
  // A file that is not code has no symbol of its own. Its page lists what is in it.
  return name === "" && inside.length > 0 ? { ...at, file } : { ...at, wrong: text };
}

// ---------- words ----------

/** What is done to the thing that is used, and the word before the one that does it */
const PASSIVE = {
  import: ["imported"], call: ["called"], ref: ["used"], field: ["used as a field"], inherits: ["built on"], overrides: ["replaced"],
  web: ["called over the web"], relation: ["named as a related table"], table: ["used as a table"], column: ["used as a column"],
  setting: ["read as a setting"], contract: ["served"], runs: ["started"], queue: ["gets work through a queue", " from "],
  package: ["asked for as a package"],
};

/**
 * The words for each family of links. `line` says what the one at the end of a line does to the one at its
 * start. `count` says how many links two repositories have, with `its` for the repository that is used.
 */
const FAMILY = {
  code: { name: "Code", line: "uses its code", count: (n, its) => `${many(n, "use")} of ${its} code` },
  web: { name: "Web calls", line: "calls it over the web", count: (n) => `${many(n, "call")} over the web` },
  data: { name: "Tables and columns", line: "reads or writes its tables", count: (n, its) => `${many(n, "use")} of ${its} tables and columns` },
  contract: { name: "Contracts", line: "serves its contract", count: (n, its) => `${many(n, "route")} that ${n === 1 ? "serves" : "serve"} ${its} contract` },
  setting: { name: "Settings", line: "reads a setting that it sets", count: (n, its) => `${many(n, "read")} of ${its} settings` },
  runs: { name: "Programs that a config line starts", line: "starts its program", count: (n, its) => `${many(n, "config line")} that ${n === 1 ? "starts" : "start"} ${its} code` },
  queue: { name: "Queues and topics", line: "sends work that it handles", count: (n, its) => `${many(n, "place")} that ${n === 1 ? "sends" : "send"} work to ${its} handlers` },
  package: { name: "Packages", line: "asks for its package", count: (n, its) => `${many(n, "line")} that ${n === 1 ? "asks" : "ask"} for ${its} package` },
};

/** The plain name of each kind of thing */
const KIND = {
  module: "File", class: "Class", function: "Function", method: "Method", variable: "Variable", table: "Database table",
  column: "Column of a table", setting: "Setting", service: "Service in a config file", operation: "Operation of a contract",
  command: "Config line that starts a program", package: "Package",
};
const kindOf = (symbol) => KIND[symbols.kind[symbol]] ?? symbols.kind[symbol];

/** The families that somebody chose to hide */
const off = new Set();
const isOn = (link) => !off.has(map.familyOf(link));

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
    case "setting": return ["reads the setting ", ...what];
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

const symbolLink = (symbol, text = title(symbol)) => h("a", { class: "name", href: address({ symbol }) }, code(text));

const isLikely = () => h("span", { class: "sure", title: LIKELY }, "(likely)");
/** The name of another repository, on a row of a list that is not sorted by repository */
const inRepo = (symbol, own) => (map.repoOf(symbol) === own ? "" : h("span", { class: "in" }, `in ${map.shortNames[map.repoOf(symbol)]}`));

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
  const picture = main.querySelector(".stage > svg");
  if (!picture || !isSeen(picture)) return;
  const base = picture.getBoundingClientRect();
  const box = (el, shift) => {
    const r = el.getBoundingClientRect();
    const middle = r.top + Math.min(r.height / 2, 19) - base.top + shift;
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
    // Lines of two kinds between the same two things run side by side.
    const shift = line.shift ?? 0;
    const [a, b] = [box(line.seen.from, shift), box(line.to, shift)];
    let path;
    let turns = "";
    const tip = `url(#tip-${line.family ?? ""})`;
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
    const el = svg("path", { d: path, class: `edge ${line.look}` });
    if (line.width) el.style.setProperty("--width", line.width);
    if (turns) el.setAttribute("marker-end", turns);
    line.path = el;
    paths.push(el);
  }
  picture.querySelector("g").replaceChildren(...paths);
}

function stage(look, ...columns) {
  const tip = (family) => svg("marker", { id: `tip-${family}`, viewBox: "0 0 8 8", refX: 5, refY: 4, markerWidth: 8, markerHeight: 8,
    markerUnits: "userSpaceOnUse", orient: "auto" }, svg("path", { class: `tip f-${family}`, d: "M0 0L8 4L0 8z" }));
  const picture = svg("svg", { "aria-hidden": "true" }, svg("defs", null, ...["", ...FAMILIES].map(tip)), svg("g"));
  const el = h("div", { class: `stage ${look}` }, picture, columns);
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

/** A short piece of the line of one family, as the lines of the page draw it */
const sample = (family) => svg("svg", { class: "sample", viewBox: "0 0 26 6", "aria-hidden": "true" },
  svg("path", { class: `edge f-${family}`, d: "M0 3H26" }));

/**
 * What each line means, with a switch for each family that hides it. Only the families that this
 * page has are listed.
 */
function key(present, ...extra) {
  const change = (family) => (e) => {
    if (e.target.checked) off.delete(family);
    else off.add(family);
    show();
    main.querySelector(`.key input[value="${family}"]`)?.focus({ preventScroll: true });
  };
  const all = FAMILIES.filter((f) => present.has(f));
  if (all.length === 0) return "";
  return h("div", { class: "key", role: "group", "aria-label": "Kinds of line. Untick one to hide it" }, h("b", null, "Lines. Untick one to hide it:"),
    all.map((f) => h("label", null, h("input", { type: "checkbox", value: f, checked: !off.has(f), onchange: change(f) }), sample(f), FAMILY[f].line)),
    extra);
}

// ---------- lists ----------

/** Shows the first rows, and the others when somebody asks */
function list(rows, make, most = FIRST) {
  const ul = h("ul");
  const box = h("div", null, ul);
  let next = 0;
  const show = (count) => {
    ul.append(...rows.slice(next, next + count).flatMap((row) => make(row)));
    next += count;
    box.querySelector(".more")?.remove();
    const rest = rows.length - next;
    if (rest > 0) box.append(h("button", { class: "more", type: "button", onclick: () => (show(100), draw()) }, `Show ${rest > 100 ? "100 of " : ""}${rest.toLocaleString("en")} more`));
  };
  // Leaving out one or two rows saves nothing.
  show(rows.length <= most + 2 ? rows.length : most);
  return box;
}

/**
 * One group that opens and closes for each `[head, rows, count]`. The first groups are open, until
 * the page holds enough rows. `line` says how to join a closed group.
 */
function grouped(all, make, line, isClosed = false) {
  let left = OPEN;
  return all.map(([head, rows, count = rows.length]) => {
    const size = Math.min(rows.length, FIRST);
    const open = !isClosed && (size <= left || left === OPEN);
    if (open) left -= size;
    const box = h("details", { class: "group" }, h("summary", null, head, h("span", { class: "count" }, count.toLocaleString("en"))));
    const fill = () => box.append(list(rows, make));
    if (open) {
      fill();
      box.open = true;
    } else {
      box.addEventListener("toggle", fill, { once: true });
    }
    line(box, rows);
    return box;
  });
}

/**
 * One group for each repository, as `codemozo breaks` lists them. `rows` are `{symbol, likely, ...}`.
 * In each group the certain rows come first, and a small heading starts the likely ones.
 */
function byRepo(rows, own, make, line, { isClosed = false, count = (all) => all.length } = {}) {
  const repo = new Map();
  for (const row of rows) {
    const r = map.repoOf(row.symbol);
    if (!repo.has(r)) repo.set(r, []);
    repo.get(r).push(row);
  }
  // Other repositories first: what they do is the hardest to know.
  const sorted = [...repo].sort(([a, x], [b, y]) => (a === own) - (b === own) || y.length - x.length || a - b);
  const starts = new Set();
  for (const [, all] of sorted) {
    all.sort((a, b) => Boolean(a.likely) - Boolean(b.likely));
    const first = all.findIndex((row) => row.likely);
    if (first > 0) starts.add(all[first]);
  }
  const row = (r) => (starts.has(r) ? [h("li", { class: "split" }, "Likely"), make(r)] : [make(r)]);
  return grouped(sorted.map(([r, all]) => [h("span", { title: repos[r] }, map.shortNames[r]), all, count(all)]), row, line, isClosed);
}

/** One group for each family of links, with its name as a heading. `rows` are `{family, symbol, ...}`. */
function byFamily(rows, own, make, line) {
  const sorted = FAMILIES.filter((f) => !off.has(f)).map((f) => [f, rows.filter((row) => row.family === f)]).filter(([, all]) => all.length > 0);
  // Other repositories first: what they do is the hardest to know.
  for (const [, all] of sorted) all.sort((a, b) => (map.repoOf(a.symbol) === own) - (map.repoOf(b.symbol) === own));
  return grouped(sorted.map(([f, all]) => [h("span", { class: "family" }, sample(f), FAMILY[f].name), all]), (row) => [make(row)],
    (box, all) => line(box, all, sorted.find(([, x]) => x === all)[0]));
}

/** Uses of the same thing in one row. With `withFamily`, a thing has one row for each family of links. */
function merged(uses, by, withFamily = false) {
  const rows = new Map();
  for (const use of uses) {
    const symbol = by(use);
    const family = withFamily ? map.familyOf(use.link) : "";
    const key = `${family}:${symbol}`;
    if (!rows.has(key)) rows.set(key, { symbol, family, uses: [] });
    rows.get(key).uses.push(use);
  }
  for (const row of rows.values()) row.likely = row.uses.every((u) => map.isLikely(u));
  return [...rows.values()];
}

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

/** Someone who uses it. With `own`, the row names its repository when that is another one. */
function userRow({ symbol, uses, likely }, isOne, own) {
  const at = [...new Set(uses.map((u) => links.line[u.link]))].sort((a, b) => a - b);
  return h("li", { class: "row" }, symbolLink(symbol, user(symbol)),
    h("p", null, said(uses, isOne), likely ? [" ", isLikely()] : "", own === undefined ? "" : [" ", inRepo(symbol, own)]),
    place(map.fileOf(symbol), at[0], at.length - 1), why(() => uses.slice(0, 20).map(proof)));
}

/** Something that it uses */
function usedRow({ symbol, uses, likely }, isOne, own) {
  const words = new Map(uses.map((u) => PASSIVE[links.kind[u.link]] ?? ["used"]));
  const by = isOne ? "" : [[...words.values()][0] ?? " by ", ...listed(uses.map((u) => user(links.from[u.link])))];
  return h("li", { class: "row" }, symbolLink(symbol),
    h("p", null, [...words.keys()].join(", "), by, likely ? [" ", isLikely()] : "", " ", inRepo(symbol, own)),
    place(map.fileOf(symbol), symbols.line[symbol]), why(() => uses.slice(0, 20).map(proof)));
}

function column(heading, text, look, ...children) {
  const empty = children.flat(Infinity).filter(Boolean).length === 0 ? h("p", { class: "empty" }, "Nothing that was read.") : "";
  return h("div", { class: `column ${look}` }, h("h2", null, heading), h("p", null, text), children, empty);
}

/** A number, with a bar that lets the eye find the most used ones */
function usedCount(count, most) {
  return h("span", { class: "used", title: `Used in ${many(count, "other place")}` },
    h("b", null, count.toLocaleString("en")),
    h("i", { style: `transform:scaleX(${most > 0 ? Math.sqrt(count / most) : 0})` }));
}

/** One line of the numbers at the top of an answer */
const total = (look, count, ...text) => h("div", null, h("i", { class: look }), h("dt", null, text), h("dd", null, count.toLocaleString("en")));
const inRepos = (count) => (count === 1 ? "in 1 repository" : `in ${count} repositories`);
/** `, in 2 repositories` after a number that is not zero */
const where = (count, repos) => (count === 0 ? "" : `, ${inRepos(repos)}`);
/** `8 certain, 2 likely`, when some are likely */
const sureness = (all, likely) => (likely === 0 ? "" : h("small", null, `${all - likely} certain, ${likely} likely`));

// ---------- level 1: the question, and all repositories ----------

/** The big box that the page opens with */
function question() {
  const input = h("input", { id: "ask", type: "search", placeholder: "A name, or a part of it", autocomplete: "off", spellcheck: "false",
    role: "combobox", "aria-labelledby": "question", "aria-expanded": "false", "aria-controls": "ask-found", "aria-autocomplete": "list" });
  const fits = h("div", { id: "ask-found", class: "found", role: "listbox", "aria-label": "What fits", hidden: true });
  searchBox(input, fits);
  // The things that the most other repositories use are good first questions.
  const users = new Map();
  links.to.forEach((to, link) => {
    const from = links.from[link];
    if (symbols.name[to] === "" || map.isTest(from) || map.isTest(to) || map.repoOf(from) === map.repoOf(to)) return;
    if (!users.has(to)) users.set(to, new Set());
    users.get(to).add(map.repoOf(from));
  });
  const most = [...users].sort(([a, x], [b, y]) => y.size - x.size || a - b).slice(0, 3);
  const examples = most.length === 0 ? "" : h("p", { class: "try" }, "For example: ", most.map(([s], i) => [i === 0 ? "" : ", ", symbolLink(s)]));
  return h("section", { class: "ask" }, h("h1", { id: "question", tabindex: "-1" }, "What do you want to change?"),
    h("p", null, "Type the name of a function, class, file, table, setting, route or repository. ",
      "This page shows what breaks, in every repository, and why."),
    h("div", { class: "search" }, input, fits), examples);
}

function home() {
  const pairs = map.pairs(tests.checked);
  const count = (p, family) => p.by[family]?.length ?? 0;
  const isShared = (p) => FAMILIES.some((f) => f !== "web" && count(p, f) > 0);
  const shared = new Set(pairs.filter(isShared).map((p) => p.used));
  const called = new Set(pairs.filter((p) => count(p, "web") + p.through.length > 0 && !shared.has(p.used)).map((p) => p.used));
  const linked = new Set(pairs.flatMap((p) => [p.user, p.used]));
  const only = [...linked].filter((r) => !shared.has(r) && !called.has(r));
  const alone = repos.map((_, r) => r).filter((r) => !linked.has(r));

  const reached = new Set(pairs.filter((p) => p.through.length > 0).map((p) => p.used));
  const all = [];
  for (const p of pairs) {
    for (const family of FAMILIES) {
      // A call that a shared package makes for others is drawn to them, not to the package.
      const made = family === "web" ? p.through.length + (shared.has(p.user) && reached.has(p.used) ? 0 : count(p, "web")) : count(p, family);
      if (made > 0) all.push({ from: p.used, to: p.user, family, count: made });
    }
  }
  const edges = all.filter((e) => !off.has(e.family));

  // Puts repositories that belong together at the same height, so that fewer lines cross.
  const columns = [[...shared], [...called], only].filter((c) => c.length > 0);
  const height = new Map();
  const number = () => columns.forEach((c) => c.forEach((r, i) => height.set(r, (i + 0.5) / c.length)));
  number();
  for (let round = 0; round < 12; round++) {
    const want = new Map();
    for (const c of columns) {
      for (const r of c) {
        const near = all.filter((e) => e.from === r || e.to === r).map((e) => height.get(e.from === r ? e.to : e.from));
        want.set(r, near.reduce((a, b) => a + b, height.get(r)) / (near.length + 1));
      }
      c.sort((a, b) => want.get(a) - want.get(b));
    }
    number();
  }

  const nodes = new Map();
  /** The links of one repository as words, for a window that is too narrow for lines */
  const near = (r, side, other, text) => {
    const by = new Map();
    for (const e of edges.filter((e) => e[side] === r)) by.set(e[other], [...(by.get(e[other]) ?? []), FAMILY[e.family].name.toLowerCase()]);
    if (by.size === 0) return "";
    return [h("h3", null, text), h("ul", null, [...by].map(([o, words]) =>
      h("li", null, h("a", { class: "name", href: address({ repo: o }), title: repos[o] }, map.shortNames[o]), ` (${words.join(", ")})`)))];
  };
  const node = (r) => {
    const users = new Set(edges.filter((e) => e.from === r).map((e) => e.to)).size;
    const uses = new Set(edges.filter((e) => e.to === r).map((e) => e.from)).size;
    const said = [users > 0 && `used by ${users}`, uses > 0 && `uses ${uses}`].filter(Boolean).join(", ");
    const words = h("details", { class: "near" }, h("summary", null, said));
    words.addEventListener("toggle", () => words.append(...[near(r, "from", "to", "Used by"), near(r, "to", "from", "It uses")].flat()), { once: true });
    const el = h("div", { class: "node", title: repos[r] },
      h("a", { class: "name", href: address({ repo: r }) }, map.shortNames[r]), h("span", { class: "count" }, said), said === "" ? "" : words);
    nodes.set(r, el);
    return el;
  };
  const texts = new Map([
    [columns.find((c) => shared.has(c[0])), ["Shared", "Other repositories use what is in them."]],
    [columns.find((c) => called.has(c[0])), ["Services", "Other repositories call them over the web."]],
    [only, ["Only use others", "No other repository uses them."]],
  ]);
  const boxes = columns.map((c) => column(...texts.get(c), "", h("div", { class: "nodes" }, c.map(node))));
  const el = stage(["", "one", "two", "three"][columns.length], ...boxes);
  // With many lines, each one is faint until somebody points at a repository.
  el.classList.toggle("busy", edges.length > 30);
  // Lines inside the last column need room on their right.
  el.classList.toggle("room", edges.some((e) => columns.at(-1).includes(e.from) && columns.at(-1).includes(e.to)));
  for (const edge of edges) {
    const { from, to, family } = edge;
    const same = edges.filter((e) => e.from === from && e.to === to);
    const shift = (same.indexOf(edge) - (same.length - 1) / 2) * 5;
    // Nearly everybody uses the shared code, so those lines stay faint until somebody points at them.
    const look = family === "code" ? { look: "f-code faint" } : { look: `f-${family}`, width: family === "web" ? 1 + Math.min(3, Math.log10(edge.count)) : 1.5 };
    join(nodes.get(from), nodes.get(to), { ...look, family, shift });
  }

  const intro = h("div", { class: "intro" }, h("h2", null, many(repos.length, "repository", "repositories")),
    h("p", null,
      h("span", { class: "wide" }, "A change travels from left to right: a repository can break the ones that its lines go to. Point at a repository to see only its lines."),
      h("span", { class: "narrow" }, "A repository can break the ones that use it. Open the line under a name to read its links.")),
    key(new Set(all.map((e) => e.family))));
  const rest = alone.length === 0 ? "" : h("section", { class: "alone" }, h("h2", null, "On their own"),
    h("p", null, "No link with another repository was found."), h("div", { class: "nodes" }, alone.map(node)));
  return [question(), intro, columns.length > 0 ? el : "", rest];
}

// ---------- level 2: one repository ----------

/** Every use between two repositories, as ways. A way is one link, or a web call with the uses that lead to it. */
function waysOf(pair) {
  const one = (link) => [{ link, uses: links.to[link], parent: -1, after: null }];
  return [...pair.through, ...FAMILIES.flatMap((f) => (pair.by[f] ?? []).map(one))];
}
const familyOfWay = (way) => map.familyOf(way.at(-1).link);
const isTestWay = (way) => map.isTest(links.from[way[0].link]);

/** Another repository, with every use between the two. `isUser` says that the other one is the user. */
function pairRow(pair, card, isUser, forOthers, withTests) {
  const other = isUser ? pair.user : pair.used;
  const all = waysOf(pair).filter((way) => isOn(way.at(-1).link));
  const inCode = withTests ? all.filter((way) => !isTestWay(way)) : all;
  const inTests = withTests ? all.filter(isTestWay) : [];
  if (all.length === 0) return null;
  const direct = inCode.filter((way) => way.length === 1);
  const through = inCode.filter((way) => way.length > 1);
  const middle = new Set(through.flatMap((way) => way.slice(1).map((s) => map.repoOf(links.from[s.link]))));
  const families = FAMILIES.filter((f) => direct.some((way) => familyOfWay(way) === f));
  const texts = [
    ...families.map((f) => {
      const count = direct.filter((way) => familyOfWay(way) === f).length;
      const made = f === "web" && forOthers ? ", made for the repositories that use it" : "";
      return [sample(f), `${FAMILY[f].count(count, isUser ? "this repository's" : "its")}${made}`];
    }),
    through.length > 0 && [sample("web"), `${many(through.length, "use")} over the web through ${[...middle].map((r) => map.shortNames[r]).join(", ")}`],
    inTests.length > 0 && [`${inCode.length > 0 ? "and " : ""}${many(inTests.length, "use")} in its tests`],
  ].filter(Boolean);
  const wayRow = (way) => {
    const [from, to] = [links.from[way[0].link], links.to[way.at(-1).link]];
    return [h("li", { class: "row" }, symbolLink(from, user(from)),
      h("p", null, active(links.kind[way.at(-1).link], [symbolLink(to)]), way.some((s) => map.isLikely(s)) ? [" ", isLikely()] : ""),
      place(map.fileOf(from), links.line[way[0].link]), why(() => [way.length === 1 ? proof(way[0]) : travel(way)]))];
  };
  const likely = (way) => way.some((s) => map.isLikely(s));
  const sorted = [...inCode].sort((a, b) => likely(a) - likely(b));
  const shown = () => [inCode.length > 0 ? list(sorted, wayRow) : "", inTests.length > 0 ? [h("h3", null, "In its tests"), list(inTests, wayRow)] : ""].flat();
  const el = h("li", { class: "row" }, h("a", { class: "name", href: address({ repo: other }), title: repos[other] }, map.shortNames[other]),
    texts.map((t) => h("p", { class: "kind-line" }, t)), why(shown, "Show them"));
  const drawn = [...new Set([...families, ...(through.length > 0 ? ["web"] : [])])];
  drawn.forEach((family, i) => {
    const look = { look: `f-${family}`, family, shift: (i - (drawn.length - 1) / 2) * 5 };
    if (isUser) join(card, el, look);
    else join(el, card, look);
  });
  return el;
}

/** A shared package that calls a service, with others that call it through the package */
const helps = (pairs, p) => pairs.some((q) => q.used === p.used && q.through.some((way) => way.slice(1).some((s) => map.repoOf(links.from[s.link]) === p.user)));
const weight = (p) => p.through.length + Object.values(p.by).reduce((sum, all) => sum + all.length, 0);

/** What breaks when something in a repository changes: the direct uses in other repositories */
function repoBreaks(repo) {
  const pairs = map.pairs(true);
  const users = pairs.filter((p) => p.used === repo).sort((a, b) => weight(b) - weight(a));
  const ways = users.flatMap(waysOf);
  const inCode = ways.filter((way) => !isTestWay(way));
  const likely = inCode.filter((way) => way.some((s) => map.isLikely(s))).length;
  const using = new Set(inCode.map((way) => map.repoOf(links.from[way[0].link]))).size;
  const families = FAMILIES.map((f) => [f, inCode.filter((way) => familyOfWay(way) === f).length]).filter(([, count]) => count > 0);
  const card = h("article", { class: "card" },
    h("header", null, h("h1", { tabindex: "-1" }, map.shortNames[repo]), h("p", null, `Repository with ${many(map.filesOf[repo].length, "file")}`)),
    h("section", null, h("h2", null, "If something in it changes"), h("dl", { class: "totals" },
      total("direct", inCode.length, `${inCode.length === 1 ? "use" : "uses"} in other repositories can break${where(inCode.length, using)}`, sureness(inCode.length, likely)),
      total("tests", ways.length - inCode.length, "more in the tests of other repositories")),
      likely > 0 ? h("p", { class: "what" }, LIKELY) : "",
      h("p", { class: "what" }, "Only uses from other repositories are counted here. To follow a change further, open the file or the function that changes: ",
        h("a", { href: address({ repo, links: true }) }, "see its files"), ".")),
    families.length === 0 ? "" : h("section", null, h("h2", null, "By kind of link"),
      h("ul", { class: "kinds" }, families.map(([f, count]) => h("li", null, sample(f), FAMILY[f].count(count, "its"))))));
  const rows = users.map((p) => pairRow(p, card, true, (p.by.web?.length ?? 0) > 0 && helps(pairs, p), true)).filter(Boolean);
  return [stage("two breaks", h("div", { class: "column middle" }, card),
    column("Can break", "These repositories use it. A change here can reach each of them.", "direct", rows.length > 0 ? h("ul", null, rows) : []))];
}

/** A repository with its files, what it uses and who uses it */
function repoPage(repo) {
  const pairs = map.pairs(tests.checked);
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
      const last = files.path[f].split("/").pop();
      // A file with nothing in it that can be used is only part of a proof, so there is nothing to open.
      const name = module !== undefined ? symbolLink(module)
        : map.inFile[f].length > 0 ? h("a", { class: "name", href: address({ file: f }) }, code(last)) : h("span", { class: "name" }, code(last));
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
    h("p", null, "If you know where they go, run ", h("code", null, "codemozo ask"), "."), h("ul", null, asked.map(question))];
  const side = (all, isUser) => {
    const rows = all.map((p) => pairRow(p, card, isUser, (p.by.web?.length ?? 0) > 0 && helps(pairs, p), false)).filter(Boolean);
    return rows.length === 0 ? [h("p", { class: "empty" }, "No other repository that was read.")] : [h("ul", null, rows)];
  };
  const present = new Set([...of("user"), ...of("used")].flatMap((p) => [...Object.keys(p.by), ...(p.through.length > 0 ? ["web"] : [])]));
  return [h("div", { class: "intro" }, key(present)), stage("three",
    column("It uses", "A change there can reach this repository.", "", side(of("user"), false), questions),
    h("div", { class: "column middle" }, card),
    column("Used by", "A change here can reach these repositories.", "", side(of("used"), true)))];
}

// ---------- level 3: one file, class, function, table, setting and so on ----------

function cardOf(symbol, ...sections) {
  return h("article", { class: "card" }, h("header", null, h("h1", { tabindex: "-1" }, code(title(symbol))),
    h("p", null, `${kindOf(symbol)} in ${map.shortNames[map.repoOf(symbol)]}`, h("br"), place(map.fileOf(symbol), symbols.line[symbol]))), sections);
}

/** How many other places use a thing, with all that is in it */
function usersOf(s) {
  const all = map.whole(s);
  return new Set([...all].flatMap((x) => map.into[x].map((l) => links.from[l])).filter((u) => !all.has(u) && shown(u))).size;
}

/** The things in a file or in a class, each with the number of other places that use it */
function insideRows(top, isFile) {
  const rows = [];
  const add = (s, depth) => {
    rows.push({ s, depth, count: usersOf(s) });
    map.children[s].forEach((c) => add(c, depth + 1));
  };
  top.forEach((s) => add(s, 0));
  const most = Math.max(0, ...rows.map((r) => r.count));
  const row = ({ s, depth, count }) => [h("li", { style: `padding-left:${depth * 18}px` },
    h("span", null, symbolLink(s, depth === 0 && isFile ? title(s) : map.shortName(s)), " ", h("span", { class: "kind" }, kindOf(s).toLowerCase())), usedCount(count, most))];
  const box = list(rows, row, 60);
  box.firstElementChild.className = "inside";
  return rows.length === 0 ? null : box;
}

function insideOf(symbol) {
  const isFile = symbols.kind[symbol] === "module";
  const inFile = map.inFile[map.fileOf(symbol)];
  const top = isFile ? inFile.filter((s) => s !== symbol && !inFile.includes(symbols.parent[s]) || symbols.parent[s] === symbol) : map.children[symbol];
  const box = insideRows(top, isFile);
  return box === null ? "" : h("section", null, h("h2", null, "Inside it, and how many other places use it"), box);
}

/** A file that is not code, as a list of settings: it has no answer of its own, only the things in it */
function filePage(file) {
  const inFile = map.inFile[file];
  const top = inFile.filter((s) => !inFile.includes(symbols.parent[s]));
  const card = h("article", { class: "card" }, h("header", null, h("h1", { tabindex: "-1" }, code(files.path[file].split("/").pop())),
    h("p", null, `${map.fileKinds[files.kind[file]] ?? "Config"} file in ${map.shortNames[files.repo[file]]}`, h("br"), place(file, 1))),
    h("section", null, h("p", { class: "what" }, "This file is not code, so nothing uses the file as a whole. Choose the thing in it that you want to change.")));
  return [stage("two", h("div", { class: "column middle" }, card),
    column("In this file", "Each one with the number of other places that use it.", "", insideRows(top, true) ?? []))];
}

function unclearRows(uses, heading, text) {
  const row = ({ symbol, use }) => h("li", { class: "row" }, symbolLink(symbol, user(symbol)),
    h("p", null, "uses ", h("span", { class: "name" }, unclear.name[use]), `: ${map.reasons[unclear.reason[use]]}`), place(map.fileOf(symbol), unclear.line[use]));
  const rows = uses.map((use) => ({ symbol: unclear.from[use], use }));
  return rows.length === 0 ? [] : [h("h2", null, heading), h("p", null, text), h("div", { class: "maybe" }, byRepo(rows, -1, row, () => {}))];
}

/** The second tab: what it uses and who uses it, under a heading for each family of links */
function connections(symbol) {
  const all = map.whole(symbol);
  const isOne = all.size === 1;
  const members = [...all];
  const own = map.repoOf(symbol);
  const use = (link) => ({ link, uses: links.to[link], parent: -1 });
  const into = members.flatMap((s) => map.into[s]).filter((l) => !all.has(links.from[l]) && shown(links.from[l])).map(use);
  const out = members.flatMap((s) => map.out[s]).filter((l) => !all.has(links.to[l])).map(use);
  const card = cardOf(symbol, insideOf(symbol));
  const look = (row) => ({ look: `f-${row.family}${row.likely ? " likely" : ""}`, family: row.family });
  const group = (rows, family) => ({ look: `f-${family}${rows.every((r) => r.likely) ? " likely" : ""}`, family });
  const used = byFamily(merged(out, (u) => links.to[u.link], true), own, (row) => {
    const el = usedRow(row, isOne, own);
    join(el, card, look(row));
    return el;
  }, (box, rows, family) => join(() => (box.open ? null : box.firstElementChild), card, group(rows, family)));
  const users = byFamily(merged(into, (u) => links.from[u.link], true), own, (row) => {
    const el = userRow(row, isOne, own);
    join(card, el, look(row));
    return el;
  }, (box, rows, family) => join(card, box.firstElementChild, { ...group(rows, family), closed: box }));
  const open = unclearRows(members.flatMap((s) => map.unclearFrom[s]), "Not settled", "It uses these too, but there is no proof of what they are.");
  const present = new Set([...into, ...out].map((u) => map.familyOf(u.link)));
  const someLikely = [...into, ...out].some((u) => map.isLikely(u));
  return [h("div", { class: "intro" }, key(present, someLikely ? h("span", { class: "pale" }, sample("code likely"), "a pale line is likely") : ""),
    someLikely ? h("p", { class: "what" }, LIKELY) : ""), stage("three",
    column("It uses", "A change there can reach it.", "", used, open),
    h("div", { class: "column middle" }, card),
    column("Used by", "A change in it can reach these.", "", users))];
}

// ---------- what breaks ----------

/** The first tab: the answer of `codemozo breaks`, with the same lists and the same numbers */
function breaksPage(symbol) {
  const answer = map.breaks(symbol);
  const { direct, indirect, notProven } = answer;
  const sum = map.totals(answer);
  const isOne = map.whole(symbol).size === 1;
  const own = map.repoOf(symbol);
  const from = (u) => links.from[u.link];
  const inTest = (row) => map.isTest(row.symbol);
  const near = merged(direct, from);
  const far = indirect.map((i) => ({ symbol: from(i.way[0]), ...i }));
  const allTests = sum.testsDirect + sum.testsIndirect;
  const nothing = sum.uses + sum.places + allTests + sum.notProven === 0;

  const card = cardOf(symbol, h("section", null, h("h2", null, "If you change it"),
    nothing ? h("p", null, "Nothing that was read uses it.") : h("dl", { class: "totals" },
      total("direct", sum.uses, `${sum.uses === 1 ? "use" : "uses"} can break${where(sum.uses, sum.useRepos)}`, sureness(sum.uses, sum.likelyUses)),
      total("indirect", sum.places, `${sum.places === 1 ? "place" : "places"} may behave differently${where(sum.places, sum.placeRepos)}`, sureness(sum.places, sum.likelyPlaces)),
      total("tests", allTests, `${allTests === 1 ? "test reaches" : "tests reach"} it`,
        allTests === 0 ? "" : h("small", null, `${sum.testsDirect} directly, ${sum.testsIndirect} through something else`)),
      total("maybe", sum.notProven, `${sum.notProven === 1 ? "use is" : "uses are"} not proven`)),
    sum.likelyUses + sum.likelyPlaces > 0 ? h("p", { class: "what" }, LIKELY) : ""));

  // Each place of the last column is joined to the direct use that it comes through.
  const nearRows = new Map();
  const nearGroups = new Map();
  const direction = (far) => {
    const through = from(far.way.at(-1));
    return () => nearRows.get(through) ?? nearGroups.get(map.repoOf(through)) ?? card;
  };
  const uses = (all) => all.reduce((count, row) => count + row.uses.length, 0);
  const first = byRepo(near.filter((r) => !inTest(r)), own, (row) => {
    const el = userRow(row, isOne);
    nearRows.set(row.symbol, el);
    join(card, el, { look: `direct ${row.likely ? "likely" : ""}` });
    return el;
  }, (box, rows) => {
    nearGroups.set(map.repoOf(rows[0].symbol), box.firstElementChild);
    join(card, box.firstElementChild, { look: "direct", closed: box });
  }, { count: uses });
  const farRow = (row) => {
    const { way } = row;
    const through = [...new Set(way.slice(1).map((s) => user(from(s))))];
    return h("li", { class: "row" }, symbolLink(row.symbol, user(row.symbol)),
      h("p", null, `${way.length} steps away, through `, listed(through), row.likely ? [" ", isLikely()] : ""),
      place(map.fileOf(row.symbol), links.line[way[0].link]), why(() => [travel(way)]));
  };
  const second = byRepo(far.filter((r) => !inTest(r)), own, (row) => {
    const el = farRow(row);
    join(direction(row), el, { look: `indirect ${row.likely ? "likely" : ""}` });
    return el;
  }, (box, rows) => {
    const ways = new Map(rows.map((r) => [map.repoOf(from(r.way.at(-1))), r]));
    for (const row of ways.values()) join(direction(row), box.firstElementChild, { look: "indirect", closed: box });
  });
  // Tests are apart from code, and closed: they do not break for the people who use the code.
  const tested = (rows, make, text) => (rows.length === 0 ? [] : [h("h3", null, text),
    h("div", { class: "tests" }, byRepo(rows, own, make, () => {}, { isClosed: true }))]);
  const nearTests = tested(near.filter(inTest), (row) => userRow(row, isOne), "Tests that use it");
  const farTests = tested(far.filter(inTest), farRow, "Tests that reach it through something else");
  return [stage("three breaks",
    h("div", { class: "column middle" }, card, unclearRows(notProven, `Not proven: ${many(notProven.length, "use")}`, "These may be uses of it. Look at them yourself.")),
    column("Can break", `They use it, so a new name or new parameters can break them.${sum.uses === 0 ? "" : ` ${many(sum.uses, "use")} ${inRepos(sum.useRepos)}.`}`, "direct", first, nearTests),
    column("May behave differently", `They reach it through something else.${sum.places === 0 ? "" : ` ${many(sum.places, "place")} ${inRepos(sum.placeRepos)}.`}`, "indirect", second, farTests))];
}

// ---------- the page around it ----------

function around(at) {
  const { symbol } = at;
  const file = symbol === undefined ? at.file : map.fileOf(symbol);
  const repo = file === undefined ? at.repo : files.repo[file];
  const crumbs = [h("a", { href: address({}) }, "All repositories")];
  if (repo !== undefined) crumbs.push(h("a", { href: address({ repo }), title: repos[repo] }, map.shortNames[repo]));
  if (file !== undefined) {
    const module = map.moduleOf[file];
    crumbs.push(h("a", { class: "crumb", href: address(module === undefined ? { file } : { symbol: module }) }, code(files.path[file])));
    const way = [];
    for (let s = symbol ?? -1; s >= 0 && s !== module; s = symbols.parent[s]) way.unshift(s);
    for (const s of way) crumbs.push(h("a", { class: "crumb", href: address({ symbol: s }) }, map.shortName(s)));
  }
  crumbs.at(-1).setAttribute("aria-current", "page");
  document.getElementById("crumbs").replaceChildren(...crumbs);
  const hasTabs = symbol !== undefined || (repo !== undefined && file === undefined);
  const tab = (text, isLinks) => h("a", { href: address({ repo: at.repo, symbol, links: isLinks }), "aria-current": isLinks === at.links && "page" }, text);
  const isStart = repo === undefined && at.wrong === undefined;
  const first = (text, architecture) => h("a", { href: address({ architecture }), "aria-current": architecture === Boolean(at.architecture) && "page" }, text);
  document.getElementById("tabs").replaceChildren(...(isStart ? [first("Repositories", false), first("Architecture", true)] : hasTabs ? [tab("What breaks", false), tab(symbol === undefined ? "Connections and files" : "Connections", true)] : []));
  const name = symbol !== undefined ? title(symbol) : file !== undefined ? files.path[file] : repo !== undefined ? map.shortNames[repo] : at.architecture ? "Architecture" : "What do you want to change?";
  document.title = `${hasTabs && !at.links ? "What breaks: " : ""}${name} - CodeMozo`;
  // The first page has the big box, so the small one at the top is not needed there.
  document.body.classList.toggle("first", isStart && !at.architecture);
}

function show() {
  const at = parse(location.hash);
  tests.checked = Boolean(at.tests);
  lines = [];
  around(at);
  let page;
  if (at.wrong !== undefined) {
    page = [h("p", { class: "note" }, "Nothing in this map is named ", h("code", null, at.wrong), ". It may have a new name. Search for it, or start from ", h("a", { href: address({}) }, "all repositories"), ".")];
  } else if (at.architecture) {
    page = architecturePage(at);
  } else if (at.symbol !== undefined) {
    page = at.links ? connections(at.symbol) : breaksPage(at.symbol);
  } else if (at.file !== undefined) {
    page = filePage(at.file);
  } else if (at.repo !== undefined) {
    page = at.links ? repoPage(at.repo) : repoBreaks(at.repo);
  } else {
    page = home();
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

/** Makes a box find things as somebody types. The big box of the first page and the small one at the top work the same way. */
function searchBox(input, fits) {
  let chosen = 0;
  const choose = (next) => {
    const all = [...fits.querySelectorAll("a")];
    chosen = Math.max(0, Math.min(next, all.length - 1));
    all.forEach((el, i) => el.setAttribute("aria-selected", i === chosen));
    all[chosen]?.scrollIntoView({ block: "nearest" });
    input.setAttribute("aria-activedescendant", all[chosen]?.id ?? "");
  };
  const close = () => {
    fits.hidden = true;
    input.setAttribute("aria-expanded", "false");
  };
  const lookFor = () => {
    const text = input.value;
    const all = map.search(text, 20);
    fits.replaceChildren(...all.map(({ kind, id, as }, i) => {
      const isSymbol = kind === "symbol";
      const name = kind === "repo" ? map.shortNames[id] : isSymbol ? title(id) : files.path[id].split("/").pop();
      const where = kind === "repo" ? "repository"
        : isSymbol ? `${kindOf(id).toLowerCase()} in ${map.shortNames[map.repoOf(id)]}, ${files.path[map.fileOf(id)]}`
          : `${map.fileKinds[files.kind[id]] ?? "file"} file in ${map.shortNames[files.repo[id]]}, ${files.path[id]}`;
      // Something that was found by its other name, as a class by the name of its table, says so.
      const other = isSymbol && as !== symbols.name[id] && symbols.name[id] !== "" ? `, also named ${as}` : "";
      return h("a", { role: "option", id: `${fits.id}-${i}`, tabindex: "-1", href: address(kind === "repo" ? { repo: id } : isSymbol ? { symbol: id } : { file: id }) },
        h("span", { class: "name" }, name), h("span", { class: "where" }, where, other));
    }));
    if (all.length === 0) fits.append(h("p", { class: "note" }, "Nothing has this in its name."));
    fits.hidden = text.trim() === "";
    input.setAttribute("aria-expanded", String(!fits.hidden));
    choose(0);
  };
  input.addEventListener("input", lookFor);
  input.addEventListener("focus", () => input.value && lookFor());
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") choose(chosen + 1);
    else if (e.key === "ArrowUp") choose(chosen - 1);
    else if (e.key === "Enter") fits.querySelectorAll("a")[chosen]?.click?.();
    else if (e.key === "Escape") close();
    else return;
    e.preventDefault();
  });
  fits.addEventListener("click", (e) => {
    if (!e.target.closest("a")) return;
    close();
    input.value = "";
    isNewPlace = true;
  });
}

/** A click outside a box closes its list. */
document.addEventListener("pointerdown", (e) => {
  for (const fits of document.querySelectorAll(".found")) {
    if (fits.hidden || e.target.closest(".search")?.contains(fits)) continue;
    fits.hidden = true;
    fits.previousElementSibling?.setAttribute("aria-expanded", "false");
  }
});

searchBox(search, found);
addEventListener("keydown", (e) => {
  if (e.key !== "/" || e.target.closest("input")) return;
  e.preventDefault();
  (document.getElementById("ask") ?? search).focus();
});

new ResizeObserver(draw).observe(main);
show();
