"use strict";

// Reads the map and answers questions about it. Nothing here touches the page, so a test can run it
// and compare the answers with the ones of `codemozo breaks`.

/** For each of `count` things, the positions in `keys` that point to it */
function groupBy(count, keys) {
  const out = Array.from({ length: count }, () => []);
  keys.forEach((key, i) => {
    if (key >= 0) out[key].push(i);
  });
  return out;
}

const lastName = (name) => name.slice(name.lastIndexOf(".") + 1);

/**
 * Every kind of link is in one family. The page gives each family one name, one colour and one switch.
 * A kind that is not here yet is shown as a use of code, so that a new kind is never lost.
 */
const FAMILY_OF = {
  import: "code", call: "code", ref: "code", field: "code", inherits: "code", overrides: "code",
  web: "web",
  table: "data", column: "data", relation: "data",
  contract: "contract",
  setting: "setting",
  runs: "runs",
  queue: "queue",
  package: "package",
};
/** The families, in the order that the page shows them */
const FAMILIES = ["code", "web", "data", "contract", "setting", "runs", "queue", "package"];
const familyOf = (kind) => FAMILY_OF[kind] ?? "code";

/** Kinds of symbol whose name has dots between its parts, as `Ship.sail` or `ships.name` */
const DOTTED = new Set(["module", "class", "function", "method", "variable", "column"]);

class CodeMap {
  constructor(data) {
    const { repos, files, symbols, links, proof, unclear } = data;
    Object.assign(this, { repos, files, symbols, links, proof, unclear, reasons: data.reasons });
    this.questions = data.questions;
    this.aliases = data.aliases ?? [];
    this.fileKinds = data.fileKinds ?? [];
    this.architecture = data.architecture ?? { count: 0, systems: [] };
    const count = symbols.name.length;
    this.into = groupBy(count, links.to);
    this.out = groupBy(count, links.from);
    this.children = groupBy(count, symbols.parent);
    this.inFile = groupBy(files.path.length, symbols.file);
    this.filesOf = groupBy(repos.length, files.repo);
    this.moduleOf = this.inFile.map((all) => all.find((s) => symbols.kind[s] === "module"));
    this.unclearFrom = groupBy(count, unclear.from);
    // The proofs of all links are in one long list. This says where each one starts.
    this.proofStart = [0];
    for (const steps of links.steps) this.proofStart.push(this.proofStart.at(-1) + steps);
    this.maybe = new Map();
    for (const [use, symbol] of data.maybe) this.maybe.set(symbol, [...(this.maybe.get(symbol) ?? []), use]);
    this.unclearNamed = new Map();
    unclear.name.forEach((name, i) => {
      if (!this.unclearNamed.has(name)) this.unclearNamed.set(name, []);
      this.unclearNamed.get(name).push(i);
    });
    // Web links by the lines that set their address: a prefix, or a router that is added
    this.webLines = new Map();
    links.kind.forEach((kind, link) => {
      if (kind !== "web") return;
      for (const step of this.steps(link)) {
        if (!step.reason.startsWith("router ")) continue;
        const key = `${step.file}:${step.line}`;
        if (!this.webLines.has(key)) this.webLines.set(key, []);
        this.webLines.get(key).push(link);
      }
    });
    this.shortNames = shorten(repos);
  }

  /** The last part of a name. The name of a package or of an operation has no parts. */
  shortName(symbol) {
    const name = this.symbols.name[symbol];
    return DOTTED.has(this.symbols.kind[symbol]) ? lastName(name) : name;
  }

  familyOf(link) {
    return familyOf(this.links.kind[link]);
  }

  /** The proof of a link */
  steps(link) {
    const out = [];
    for (let i = this.proofStart[link]; i < this.proofStart[link + 1]; i++) {
      out.push({ file: this.proof.file[i], line: this.proof.line[i], reason: this.reasons[this.proof.reason[i]] });
    }
    return out;
  }

  fileOf(symbol) {
    return this.symbols.file[symbol];
  }

  repoOf(symbol) {
    return this.files.repo[this.fileOf(symbol)];
  }

  isTest(symbol) {
    this.testSymbols ??= new Set(this.symbols.test);
    return this.testSymbols.has(symbol) || this.files.test[this.fileOf(symbol)] === 1;
  }

  isLikely(used) {
    return used.parent >= 0 || this.links.likely[used.link] === 1;
  }

  /** A class with everything in it, a file with everything in it, or one function */
  whole(target) {
    const all = new Set([target]);
    const isFile = this.symbols.kind[target] === "module";
    for (const s of this.inFile[this.fileOf(target)]) {
      if (isFile || all.has(this.symbols.parent[s])) all.add(s);
    }
    return all;
  }

  /** What uses this symbol, also through the method of a parent class that it replaces */
  uses(symbol) {
    const { links } = this;
    const out = this.into[symbol].map((link) => ({ link, uses: symbol, parent: -1 }));
    const next = [symbol];
    const seen = new Set(next);
    while (next.length > 0) {
      for (const link of this.out[next.shift()]) {
        const parent = links.to[link];
        if (links.kind[link] !== "overrides" || seen.has(parent)) continue;
        seen.add(parent);
        next.push(parent);
        for (const used of this.into[parent]) {
          // Real code never gets the fake that a test made, except in that test.
          const possible = !this.isTest(symbol) || this.isTest(links.from[used]);
          const runs = links.kind[used] === "call" || links.kind[used] === "ref";
          if (runs && possible) out.push({ link: used, uses: symbol, parent });
        }
      }
    }
    return out;
  }

  /** The same answer as `codemozo breaks`. See src/breaks.rs for the reasons behind each rule. */
  breaks(target) {
    const { links, symbols } = this;
    const targets = this.whole(target);
    const order = [...targets].sort((a, b) => a - b);
    let direct = order.flatMap((t) => this.uses(t).filter((u) => !targets.has(links.from[u.link])));
    const key = (u, uses) => `${links.from[u.link]}:${links.line[u.link]}:${uses}`;
    const ofClass = new Set(direct.map((u) => key(u, u.uses)));
    direct = direct.filter((u) => {
      const parent = symbols.parent[u.uses];
      return lastName(symbols.name[u.uses]) !== "__init__" || parent < 0 || !ofClass.has(key(u, parent));
    });
    const first = (a, b) => this.isLikely(a) - this.isLikely(b);
    direct.sort((a, b) => first(a, b) || links.from[a.link] - links.from[b.link] || a.link - b.link);
    return { direct, indirect: this.indirect(targets, direct, first), notProven: this.notProven(order, targets) };
  }

  indirect(targets, direct, first) {
    const { links, symbols } = this;
    const runs = (u) => !["import", "overrides", "relation"].includes(links.kind[u.link]);
    const user = (u) => links.from[u.link];
    const at = (u) => `${this.fileOf(user(u))}:${links.line[u.link]}`;
    const seen = new Set([...targets, ...direct.map(user)]);
    const seenLines = new Set();
    const reached = new Set();
    const isNew = (set, item) => !set.has(item) && Boolean(set.add(item));
    // `after` is the use that this one leads to.
    let now = [];
    let lines = [];
    for (const used of direct.filter(runs)) {
      const step = { ...used, after: null };
      if (isNew(reached, user(step))) now.push(step);
      if (isNew(seenLines, at(step))) lines.push(step);
    }
    const out = [];
    while (now.length > 0 || lines.length > 0) {
      // The top of a file runs once: what imports the file does not use it, but a command that
      // starts the file runs it, and with it each value set at the top.
      const isFile = (s) => symbols.kind[s] === "module";
      const top = (s) => (isFile(s) ? [s] : symbols.kind[s] === "variable" && isFile(symbols.parent[s]) ? [symbols.parent[s]] : []);
      const found = now.flatMap((step) => [
        ...(isFile(user(step)) ? [] : this.uses(user(step)).filter(runs)),
        ...top(user(step)).flatMap((file) => this.uses(file).filter((u) => links.kind[u.link] === "runs")),
      ].map((u) => ({ ...u, after: step })));
      for (const step of lines) {
        const web = this.webLines.get(at(step)) ?? [];
        found.push(...web.map((link) => ({ link, uses: user(step), parent: -1, after: step })));
      }
      found.sort((a, b) => first(a, b) || a.link - b.link);
      [now, lines] = [[], []];
      for (const step of found) {
        const newUser = isNew(seen, user(step));
        if (isNew(seenLines, at(step))) lines.push(step);
        if (!newUser) continue;
        now.push(step);
        const way = [];
        for (let s = step; s; s = s.after) way.push(s);
        out.push({ way, likely: way.some((s) => this.isLikely(s)) });
      }
    }
    return out;
  }

  notProven(order, targets) {
    const { symbols, links, files, unclear } = this;
    const repo = this.repoOf(order[0]);
    const inTest = this.isTest(order[0]);
    const related = new Set([repo]);
    links.to.forEach((to, i) => {
      if (links.kind[i] !== "web" && this.repoOf(to) === repo) related.add(this.repoOf(links.from[i]));
    });
    const found = new Set(order.flatMap((t) => this.maybe.get(t) ?? []));
    for (const t of order) {
      const name = lastName(symbols.name[t]);
      if (name === "" || name.startsWith("__")) continue;
      for (const use of this.unclearNamed.get(name) ?? []) {
        const file = this.fileOf(unclear.from[use]);
        const possible = related.has(files.repo[file]) && (!inTest || files.test[file] === 1);
        const fits = symbols.kind[t] === "method" || this.reasons[unclear.reason[use]].startsWith("import");
        if (possible && fits) found.add(use);
      }
    }
    return [...found].filter((use) => !targets.has(unclear.from[use]));
  }

  /**
   * The numbers of an answer, counted as `codemozo breaks` prints them: uses and places in code,
   * tests apart, and what is not proven.
   */
  totals({ direct, indirect, notProven }) {
    const { links, symbols } = this;
    const user = (u) => links.from[u.link];
    const repos = (all) => new Set(all.map((s) => this.repoOf(s))).size;
    const uses = direct.filter((u) => !this.isTest(user(u)));
    const places = indirect.filter((i) => !this.isTest(user(i.way[0])));
    // A test counts once, by its file and its name, and as direct when it uses the change itself.
    const tests = new Map();
    const add = (s, isDirect) => {
      const key = `${this.fileOf(s)}:${symbols.name[s]}`;
      if (this.isTest(s) && symbols.name[s] !== "" && !tests.has(key)) tests.set(key, isDirect);
    };
    direct.forEach((u) => add(user(u), true));
    indirect.forEach((i) => add(user(i.way[0]), false));
    const testsDirect = [...tests.values()].filter(Boolean).length;
    return {
      uses: uses.length,
      likelyUses: uses.filter((u) => this.isLikely(u)).length,
      useRepos: repos(uses.map(user)),
      places: places.length,
      likelyPlaces: places.filter((i) => i.likely).length,
      placeRepos: repos(places.map((i) => user(i.way[0]))),
      testsDirect,
      testsIndirect: tests.size - testsDirect,
      notProven: notProven.length,
    };
  }

  /**
   * Which repository uses which. `by` holds the links of each family. A web call that a shared package makes for its users counts for
   * them: `through` holds each call with the uses of the package that lead to it.
   */
  pairs(withTests) {
    const { links } = this;
    const all = new Map();
    const pair = (user, used) => {
      const key = `${user}>${used}`;
      if (!all.has(key)) all.set(key, { user, used, by: {}, through: [] });
      return all.get(key);
    };
    const skip = (link) => !withTests && this.isTest(links.from[link]);
    links.from.forEach((from, link) => {
      const [user, used] = [this.repoOf(from), this.repoOf(links.to[link])];
      if (skip(link)) return;
      const isWeb = links.kind[link] === "web";
      if (user !== used) {
        const { by } = pair(user, used);
        (by[this.familyOf(link)] ??= []).push(link);
      }
      if (!isWeb || this.isTest(from)) return;
      const seen = new Set([from]);
      const next = [{ link, uses: links.to[link], parent: -1, after: null }];
      while (next.length > 0) {
        const step = next.shift();
        for (const link of this.into[links.from[step.link]]) {
          const caller = links.from[link];
          if (!["call", "ref"].includes(links.kind[link]) || seen.has(caller) || skip(link)) continue;
          seen.add(caller);
          const before = { link, uses: links.to[link], parent: -1, after: step };
          if (this.repoOf(caller) === user) {
            next.push(before);
          } else if (this.repoOf(caller) !== used) {
            const way = [];
            for (let s = before; s; s = s.after) way.push(s);
            pair(this.repoOf(caller), used).through.push(way);
          }
        }
      }
    });
    return [...all.values()];
  }

  /** Names, files and repositories that fit what somebody types, the best first */
  search(text, most) {
    const wanted = text.trim().toLowerCase();
    if (wanted === "") return [];
    const found = new Map();
    const add = (kind, id, name, extra, last) => {
      const full = name.toLowerCase();
      if (!full.includes(wanted)) return;
      const end = last === undefined ? full.slice(full.lastIndexOf("/") + 1) : last.toLowerCase();
      const fit = end === wanted || full === wanted ? 0 : end.startsWith(wanted) || full.startsWith(wanted) ? 1 : end.includes(wanted) ? 2 : 3;
      // With the same letters, the name that is written as it was typed comes first.
      const rank = fit * 1000 + extra + Math.min(full.length, 400) + (name.includes(text.trim()) ? 0 : 1);
      const key = `${kind}:${id}`;
      // Something with two names is listed once, under the name that fits best.
      if (!found.has(key) || found.get(key).rank > rank) found.set(key, { kind, id, rank, as: name });
    };
    this.repos.forEach((name, id) => add("repo", id, name, -400));
    this.files.path.forEach((path, f) => {
      // A file with nothing in it that can be used, such as a list of services, has no page.
      if (this.inFile[f].length === 0) return;
      const full = `${this.repos[this.files.repo[f]]}/${path}`;
      const name = wanted.includes("/") ? full : path.slice(path.lastIndexOf("/") + 1);
      const module = this.moduleOf[f];
      // A file that is not code has no symbol of its own. Its page lists what is in it.
      if (module === undefined) add("file", f, name, this.files.test[f] * 500);
      else add("symbol", module, name, this.files.test[f] * 500);
    });
    this.symbols.name.forEach((name, s) => {
      if (name !== "") add("symbol", s, name, this.isTest(s) ? 500 : 0, this.shortName(s));
    });
    // The name of a table finds the class that is the table.
    for (const [s, name] of this.aliases) add("symbol", s, name, (this.isTest(s) ? 500 : 0) + 50, name);
    return [...found.values()].sort((a, b) => a.rank - b.rank || a.id - b.id).slice(0, most);
  }
}

/** Leaves out what all names start with, and an id that a tool added at the end of every name. */
function shorten(names) {
  if (names.length < 2) return [...names];
  let start = names[0];
  for (const name of names) while (!name.startsWith(start)) start = start.slice(0, -1);
  start = start.slice(0, start.lastIndexOf("-") + 1);
  const id = /-[0-9a-f]{7,40}$/;
  const cut = names.every((n) => id.test(n)) ? names.map((n) => n.replace(id, "")) : names;
  const short = cut.map((n) => n.slice(start.length));
  return new Set(short).size === names.length && short.every((n) => n !== "") ? short : [...names];
}
