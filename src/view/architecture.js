"use strict";

// The Architecture tab: how a system is built, drawn from its Docker Compose file. The places of the
// boxes and the ways of the lines come from CodeMozo; this draws them and says what proves a use.
// Only the last part touches the page, so a test can run the rest.

// ---------- what proves a use ----------

/**
 * The sentences for one use, one for each proof. A sentence is a list of texts, `{ name }` and
 * `{ file, line }`. `kindOf` says what a file was read as.
 */
function sentences(system, use, kindOf) {
  const to = { name: system.parts[use.to].name };
  return use.proof.map(({ service, setting, file, line, readFile, readLine }) => {
    const from = { name: service };
    const place = { file, line };
    if (setting === null) return [from, " waits for ", to, ", ", place];
    const by = { name: setting };
    if (setting.startsWith("traefik.")) return [from, " sends requests to ", to, ", by the label ", by, " in ", place];
    if (kindOf(file) === "Gateway") return [from, " sends requests to ", to, ", by ", by, " in ", place];
    if (setting === "command" || setting === "entrypoint") return ["the ", by, " of ", from, " names ", to, ", ", place];
    if (readFile !== null) return [from, " reads ", by, " in ", { file: readFile, line: readLine }, ", and its address is in ", place];
    return ["the settings of ", from, " name ", to, " in ", by, ", ", place];
  });
}

// ---------- the address of the tab ----------

/** What stands after the `?` in the address. Only what is not the usual choice is written. */
function tabAddress({ compose, start }) {
  const option = (name, value) => (value === undefined ? [] : [`${name}=${encodeURIComponent(value)}`]);
  return ["architecture", ...option("file", compose), ...option("start", start)].join("&");
}

function tabOptions(options) {
  const read = (name) => {
    const text = options.find((o) => o.startsWith(`${name}=`))?.slice(name.length + 1);
    try {
      return text === undefined ? undefined : decodeURIComponent(text);
    } catch {
      return undefined;
    }
  };
  return { compose: read("file"), start: read("start") };
}

// ---------- the drawing ----------

/** Each colour in light and in dark */
const TONES = {
  sheet: ["#ffffff", "#1b1f1e"], ink: ["#17201d", "#e7ecea"], soft: ["#55625d", "#a0aca7"],
  accent: ["#2563c9", "#6ea8f7"], card: ["#ffffff", "#262b2a"], edge: ["#dfe5e2", "#3a4240"], calm: ["#a9b5b0", "#5f6b66"],
  Open: ["#2a6fc0", "#7fb4f5"], Used: ["#2f7a45", "#7fc593"], Data: ["#a4581c", "#e79b60"], Alone: ["#7a4bb0", "#b996ea"], Once: ["#5b6472", "#9aa6b8"],
  store: ["#c06a26", "#e79b60"], plain: ["#8593a0", "#8b98a6"], white: ["#ffffff", "#ffffff"],
};

/** The two letters and the colour of a language */
const LANGUAGES = {
  Go: ["Go", "#0a7ea4"], "C#": ["C#", "#7a3fb0"], Python: ["Py", "#2f6ea5"], "TypeScript and JavaScript": ["TS", "#2f6fc4"], TypeScript: ["TS", "#2f6fc4"],
  JavaScript: ["JS", "#8a7400"], Java: ["Ja", "#b4551a"], Kotlin: ["Kt", "#7f52c4"], Rust: ["Rs", "#9c4a2a"], Ruby: ["Rb", "#b3262e"], PHP: ["Ph", "#5d64a8"],
  "C++": ["C+", "#2b5f94"], Elixir: ["Ex", "#6b4a86"], Scala: ["Sc", "#b52b34"], Swift: ["Sw", "#c2491d"], Dart: ["Da", "#0b6f8f"],
};

const NARROW = /[iljtfrI.,:;'|!()[\]\-1 ]/;
const WIDE = /[mwMW@%]/;

/** About how wide a text is. The page and the saved picture have no other way to know it. */
function wide(text, size) {
  let sum = 0;
  for (const letter of text) sum += NARROW.test(letter) ? 0.36 : WIDE.test(letter) ? 0.9 : /[A-Z]/.test(letter) ? 0.7 : 0.59;
  return sum * size;
}

function cut(text, size, room) {
  if (wide(text, size) <= room) return text;
  const letters = [...text];
  while (letters.length > 1 && wide(`${letters.join("")}…`, size) > room) letters.pop();
  return `${letters.join("")}…`;
}

/** The largest of these sizes that a text has room for, or the last one */
const fit = (text, sizes, room) => sizes.find((size) => wide(text, size) <= room) ?? sizes.at(-1);

/** A line with round corners, and the point at its end */
function smooth(points, look, size) {
  const [x, y] = points.at(-1);
  const [u, v] = points.at(-2);
  const [dx, dy] = [Math.sign(x - u), Math.sign(y - v)];
  const way = [...points.slice(0, -1), [x - dx * (size - 1), y - dy * (size - 1)]];
  let d = `M${way[0][0]} ${way[0][1]}`;
  for (let i = 1; i + 1 < way.length; i++) {
    const [a, b, c] = [way[i - 1], way[i], way[i + 1]];
    const far = (p) => Math.abs(p[0] - b[0]) + Math.abs(p[1] - b[1]);
    const r = Math.min(10, far(a) / 2, far(c) / 2);
    const to = (p) => `${b[0] + Math.sign(p[0] - b[0]) * r} ${b[1] + Math.sign(p[1] - b[1]) * r}`;
    d += ` L${to(a)} Q${b[0]} ${b[1]} ${to(c)}`;
  }
  return [["path", { ...look, d: `${d} L${way.at(-1).join(" ")}` }], tip([x, y], [dx, dy], look.stroke, size)];
}

function tip([x, y], [dx, dy], fill, size) {
  const [bx, by, half] = [x - dx * size, y - dy * size, size / 2];
  return ["path", { fill, d: `M${x} ${y} L${bx - dy * half} ${by - dx * half} L${bx + dy * half} ${by + dx * half} Z` }];
}

/** A soft line between two boxes, for the uses of the part that was clicked */
function curve([x, y, w, h], [u, v, p, q], isTold) {
  const look = { fill: "none", stroke: "accent", "stroke-width": 2, ...(isTold ? { "stroke-dasharray": "6 5" } : {}) };
  let from, to, bend, way;
  if (u >= x + w || x >= u + p) {
    const right = u > x ? 1 : -1;
    [from, to, way] = [[right > 0 ? x + w : x, y + h / 2], [right > 0 ? u : u + p, v + q / 2], [right, 0]];
    const middle = (from[0] + to[0]) / 2;
    bend = [middle, from[1], middle, to[1]];
  } else {
    // Boxes above each other: around their right side, so that the line hides no name between them
    [from, to, way] = [[x + w, y + h / 2], [u + p, v + q / 2], [-1, 0]];
    const out = 24 + Math.min(26, Math.abs(to[1] - from[1]) / 10);
    bend = [from[0] + out, from[1], to[0] + out, to[1]];
  }
  const end = [to[0] - way[0] * 8, to[1] - way[1] * 8];
  const d = `M${from.join(" ")} C${bend.join(" ")} ${end.join(" ")}`;
  return [["path", { ...look, d }], ["path", { class: "dots", d }], tip(to, way, "accent", 9)];
}

function icon({ tile, language }, x, y, size) {
  const middle = x + size / 2;
  if (tile === "store") {
    const [r, top, low] = [size / 2 - 3, y + 7, y + size - 6];
    return [["path", { fill: "store", d: `M${x + 3} ${top} a${r} 4.5 0 0 1 ${2 * r} 0 V${low} a${r} 4.5 0 0 1 ${-2 * r} 0 Z` }],
      ["path", { fill: "none", stroke: "card", "stroke-width": 1.8, d: `M${x + 3} ${top} a${r} 4.5 0 0 0 ${2 * r} 0` }]];
  }
  if (tile === "queue") {
    const step = (size - 4) / 3;
    return [0, 1, 2].map((i) => ["rect", { fill: "store", x: x + 2 + i * step, y: y + 6, width: step - 2.5, height: size - 12, rx: 2 }]);
  }
  if (language) {
    const [letters, fill] = LANGUAGES[language] ?? [language.slice(0, 2), "#5b6472"];
    return [["rect", { fill, x, y, width: size, height: size, rx: 7 }],
      ["text", { fill: "white", "font-size": 11, "font-weight": 700, "text-anchor": "middle", x: middle, y: y + size / 2 + 4 }, letters]];
  }
  return [["circle", { fill: "plain", cx: middle, cy: y + size / 2, r: size / 2 - 7 }],
    ["circle", { fill: "none", stroke: "card", "stroke-width": 1.8, cx: middle, cy: y + size / 2, r: 3 }]];
}

/**
 * The whole picture as `[tag, properties, ...children]`. A colour is a name in TONES. `chosen` is the
 * part that was clicked, or null.
 */
function drawing(system, picture, chosen) {
  const { parts, uses } = system;
  const boxes = [new Map(), new Map()];
  for (const [isGroup, i, ...box] of picture.boxes) boxes[isGroup].set(i, box);
  // A part that is only counted has no box of its own, so its lines go to its group.
  const boxOf = (p) => boxes[0].get(p) ?? boxes[1].get(picture.groups.findIndex((g) => g.more.includes(p)));
  const mine = chosen === null ? [] : uses.filter((u) => u.from === chosen || u.to === chosen);
  const near = new Set([chosen, ...mine.flatMap((u) => [u.from, u.to])]);
  const dim = (isDim, much) => (chosen !== null && isDim ? { opacity: much } : {});

  const frame = ([x, y, width, height], title, tone) => [
    ["rect", { fill: tone, "fill-opacity": 0.08, x, y, width, height, rx: 13 }],
    ["text", { fill: tone, "font-size": fit(title, [12, 11, 10], width - 20), "font-weight": 600, x: x + 13, y: y + 20 },
      ["title", {}, title], cut(title, fit(title, [12, 11, 10], width - 20), width - 20)]];
  const frames = picture.groups.flatMap((g, i) => (g.framed ? frame(boxes[1].get(i), g.title, g.look) : []));
  if (picture.strip) frames.push(...frame(picture.strip, "Used by nearly everything, lines left out", "Once"));

  const [sx, sy, sw] = [picture.person[0], picture.person[1], picture.person[2]];
  const [middle, start] = [sy + 40, boxes[0].get(picture.main[0])];
  const bold = { fill: "none", stroke: "accent", "stroke-width": 4, "stroke-linecap": "round" };
  // Only the settings say it, and no code was found that reads them.
  const dashed = (line, dashes) => (line.inCode ? {} : { "stroke-dasharray": dashes });
  const thin = (line) => ({ fill: "none", stroke: "calm", "stroke-width": line.whole ? 3 : 1.5, ...dashed(line, line.whole ? "9 6" : "5 4") });
  const lines = picture.lines.filter((l) => !l.main).flatMap((l) => smooth(l.points, thin(l), 9));
  lines.push(...smooth([[sx + sw - 2, middle], [start[0] - 1, middle]], bold, 14));
  lines.push(...picture.lines.filter((l) => l.main).flatMap((l) => smooth(l.points, { ...bold, ...dashed(l, "10 9") }, 14)));

  const isOpen = parts[picture.main[0]].port !== null;
  const person = ["g", { fill: "accent" }, ["circle", { cx: sx + sw / 2, cy: middle - 18, r: 12 }],
    ["path", { d: `M${sx + sw / 2 - 22} ${middle + 20} a22 24 0 0 1 44 0 Z` }],
    ["text", { fill: "ink", "font-size": 12, "font-weight": 600, "text-anchor": "middle", x: sx + sw / 2, y: middle + 38 }, isOpen ? "People" : "Start"]];

  const card = (p) => {
    const part = parts[p];
    const [x, y, width, height] = boxes[0].get(p);
    const big = height > 40;
    const [size, pad, gap] = big ? [36, 12, 11] : [26, 8, 8];
    const [left, half, room] = [x + pad + size + gap, y + height / 2, width - 2 * pad - size - gap];
    const inStrip = picture.stripParts.includes(p);
    const said = inStrip || picture.busy.includes(p) ? `${inStrip ? "" : `${part.say}, `}used by ${part.usedBy}${inStrip ? ` of ${system.services}` : ""}` : part.say;
    // A name on the main path gets smaller before it is cut.
    const letters = big ? fit(part.name, [17, 15, 13], room) : 12.5;
    const look = p === chosen ? { stroke: "accent", "stroke-width": 2 } : { stroke: "edge", "stroke-width": 1 };
    return ["g", { class: big ? "part big" : "part", tabindex: 0, role: "button", "data-part": p, "aria-pressed": p === chosen, "aria-label": `${part.name}, ${said}`, ...dim(!near.has(p), 0.3) },
      ["title", {}, part.name],
      ["rect", { class: "back", fill: "card", ...look, x, y, width, height, rx: big ? 12 : 9 }],
      ...icon(part, x + pad, half - size / 2, size),
      ["text", { fill: "ink", "font-size": letters, "font-weight": 600, x: left, y: half - 2 }, cut(part.name, letters, room)],
      ["text", { fill: "soft", "font-size": 11, x: left, y: half + 13 }, cut(said, 11, room)]];
  };
  // In the order that a reader would take: the main path first
  const order = [...picture.main, ...picture.groups.flatMap((g) => g.parts), ...picture.stripParts];
  const more = picture.groups.flatMap((g, i) => {
    if (g.more.length === 0) return [];
    const [x, y, width, height] = boxes[1].get(i);
    const names = g.more.map((p) => parts[p].name).join(", ");
    return [["text", { fill: "soft", "font-size": 12, "text-anchor": "middle", x: x + width / 2, y: y + height - 26 }, ["title", {}, names], `and ${g.more.length} more`]];
  });
  const hot = mine.flatMap((u) => (boxOf(u.from) && boxOf(u.to) && boxOf(u.from) !== boxOf(u.to) ? curve(boxOf(u.from), boxOf(u.to), !u.inCode) : []));
  return ["svg", { viewBox: `0 0 ${picture.width} ${picture.height}`, role: "group", "aria-label": "The parts of the system and which part uses which" },
    ...frames, ["g", dim(true, 0.13), ...lines], person, ...order.map(card), ...more, ["g", {}, ...hot]];
}

const PAGE_ONLY = /^(class|tabindex|role|data-|aria-)/;
/** What no XML may have: signs without a picture, and halves of letters */
const NO_XML = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]|\p{Cs}/gu;
const escaped = (text) => String(text).replace(NO_XML, "\ufffd").replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** The picture as a file that any program can show: light colours, and nothing from outside */
function pictureFile(system, picture, chosen, name) {
  const write = (node) => {
    if (typeof node === "string") return escaped(node);
    const [tag, props, ...children] = node;
    if (props.class === "dots") return "";
    const kept = Object.entries(props).filter(([key]) => !PAGE_ONLY.test(key));
    const text = kept.map(([key, value]) => ` ${key}="${escaped(TONES[value]?.[0] ?? value)}"`).join("");
    return `<${tag}${text}>${children.map(write).join("")}</${tag}>`;
  };
  const [, , ...inside] = drawing(system, picture, chosen);
  const { width, height } = picture;
  const back = ["rect", { fill: "sheet", x: 0, y: 0, width, height }];
  const open = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}" font-family="system-ui, -apple-system, Segoe UI, Roboto, sans-serif">`;
  return `${open}<title>${escaped(name)}</title>${[back, ...inside].map(write).join("")}</svg>`;
}

// ---------- the page ----------

/** The list that somebody used, so that it still has the focus when the page is made again */
let usedList = null;

/** Why there is no drawing. `kinds` are the kinds of the files in the map. */
const nothingToDraw = (kinds) => (kinds.includes("Docker Compose")
  ? "The Docker Compose files here have at most one service each, so there is nothing to join in a drawing."
  : "No Docker Compose file was found, so there is nothing to draw here yet.");

function architecturePage(at) {
  const { systems, count } = map.architecture;
  const heading = h("h1", { tabindex: "-1" }, "How the system is built");
  if (systems.length === 0) {
    return [h("div", { class: "intro" }, heading, h("p", null, nothingToDraw(map.fileKinds)))];
  }
  const system = systems.find((s) => fileName(s.file) === at.compose) ?? systems[0];
  const nameOf = (picture) => system.parts[picture.main[0]].name;
  const picture = system.pictures.find((p) => nameOf(p) === at.start) ?? system.pictures[0];
  const kindOf = (file) => map.fileKinds[files.kind[file]];
  let chosen = null;

  const go = (id, compose, start) => {
    usedList = id;
    location.hash = address({ architecture: true, compose: compose === fileName(systems[0].file) ? undefined : compose, start });
  };
  const choice = (id, text, options, now, change) => (options.length < 2 ? "" : h("label", null, text,
    h("select", { id, onchange: (e) => change(e.target.value) }, options.map((o) => h("option", { value: o, selected: o === now }, o)))));
  const compose = fileName(system.file);
  const controls = h("div", { class: "controls" },
    choice("which-file", "Which file", systems.map((s) => fileName(s.file)), compose, (to) => go("which-file", to)),
    choice("start-from", "Start from", system.pictures.map(nameOf), nameOf(picture), (to) => go("start-from", compose, to === nameOf(system.pictures[0]) ? undefined : to)),
    h("button", { class: "save", type: "button", onclick: save }, "Save as picture"));
  const roll = h("div", { class: "roll" });
  const said = h("div", { class: "proof-of", "aria-live": "polite" });

  function save() {
    const folder = compose.split("/").slice(0, -1).join("-").replace(/[^\w.-]+/g, "-");
    const link = h("a", { download: `architecture-${folder}.svg`, href: URL.createObjectURL(new Blob([pictureFile(system, picture, chosen, compose)], { type: "image/svg+xml" })) });
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
  }

  const made = (node) => {
    if (typeof node === "string") return node;
    const [tag, props, ...children] = node;
    const el = svg(tag, {}, ...children.map(made));
    for (const [key, value] of Object.entries(props)) {
      if (TONES[value]) el.style.setProperty(key, `light-dark(${TONES[value].join(", ")})`);
      else el.setAttribute(key, value);
    }
    return el;
  };
  const piece = (part) => {
    if (typeof part === "string") return part;
    if (part.name !== undefined) return h("code", null, part.name);
    if ((map.inFile[part.file] ?? []).length === 0) return place(part.file, part.line);
    const module = map.moduleOf[part.file];
    return h("a", { class: "place", href: address(module === undefined ? { file: part.file } : { symbol: module }) }, code(`${files.path[part.file]}:${part.line}`));
  };

  const tell = () => {
    if (chosen === null) return [h("p", null, "Click a part to see all of its lines, and what proves each one.")];
    const part = system.parts[chosen];
    const name = () => h("code", null, part.name);
    const rows = (heading, uses) => (uses.length === 0 ? [] : [h("h2", null, heading), h("ul", null, uses.flatMap((u) => sentences(system, u, kindOf)).map((row) => h("li", null, row.map(piece))))]);
    const out = [];
    if (part.members.length > 0) out.push(h("p", null, name(), ` stands for ${many(part.members.length, "service")}: ${part.members.join(", ")}`));
    out.push(...rows([name(), " uses"], system.uses.filter((u) => u.from === chosen)), ...rows([name(), " is used by"], system.uses.filter((u) => u.to === chosen)));
    return out.length > 0 ? out : [h("p", null, "Nothing in the settings or the code joins ", name(), " to another part.")];
  };
  const show = () => {
    const drawn = made(drawing(system, picture, chosen));
    drawn.style.minWidth = `${Math.round(picture.width * 0.85)}px`;
    drawn.style.maxWidth = `${Math.round(picture.width * 1.2)}px`;
    roll.replaceChildren(drawn);
    said.replaceChildren(...tell());
  };
  const pick = (part, isKey) => {
    chosen = part === chosen ? null : part;
    show();
    if (isKey && part !== null) roll.querySelector(`[data-part="${part}"]`)?.focus();
  };
  const partOf = (e) => e.target.closest?.("[data-part]");
  roll.addEventListener("click", (e) => {
    const el = partOf(e);
    if (el) pick(Number(el.dataset.part), true);
    else if (chosen !== null) pick(null);
  });
  roll.addEventListener("keydown", (e) => {
    const el = partOf(e);
    if (el && (e.key === "Enter" || e.key === " ")) {
      e.preventDefault();
      pick(Number(el.dataset.part), true);
    } else if (e.key === "Escape" && chosen !== null) {
      const last = chosen;
      pick(null);
      roll.querySelector(`[data-part="${last}"]`)?.focus();
    }
  });
  show();

  if (usedList !== null) {
    const id = usedList;
    usedList = null;
    setTimeout(() => document.getElementById(id)?.focus());
  }
  const left = picture.leftOut === 0 ? "" : h("p", { class: "left-out" }, `${many(picture.leftOut, "line is", "lines are")} left out to keep this readable. Click a part to see all of its lines.`);
  const told = picture.lines.some((l) => !l.inCode) ? " A dashed line was found only in the settings, and not in the code." : "";
  const most = count > systems.length ? ` The list has the first ${systems.length} of ${count} files.` : "";
  return [h("div", { class: "intro" }, heading,
    h("p", null, "Drawn from ", h("code", null, compose), `: ${many(system.services, "service")}. The bold line is the way that a request probably takes. A thick grey line goes to a whole group.${told}${most}`)),
  controls, h("section", { class: "arch" }, roll, left, said)];
}
