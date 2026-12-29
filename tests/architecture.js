// Tries the parts of the Architecture tab that need no browser. tests/view.rs puts the page's own code
// and `data` in front of this and runs it.

const say = typeof console === "undefined" ? print : console.log;
const check = (isRight, text) => { if (!isRight) say(`WRONG: ${text}`); };
const { files, fileKinds, architecture } = data;
const system = architecture.systems[0];
const kindOf = (file) => fileKinds[files.kind[file]];
const plain = (piece) => (typeof piece === "string" ? piece : piece.name !== undefined ? `\`${piece.name}\`` : `${files.path[piece.file]}:${piece.line}`);

for (const use of system.uses) {
  const rows = sentences(system, use, kindOf);
  check(rows.length > 0, "a use without a sentence");
  for (const row of rows) say(`${system.parts[use.from].name} > ${system.parts[use.to].name}: ${row.map(plain).join("")}`);
}

// The address of the tab is read as it was written.
for (const at of [{}, { compose: "harbor-shop/compose.yaml" }, { compose: "a b/c&d=e?.yaml", start: "x&start=y" }, { start: "lamp" }]) {
  const back = tabOptions(tabAddress(at).split("&"));
  check(back.compose === at.compose && back.start === at.start, `address ${tabAddress(at)}`);
}
check(tabOptions(["architecture", "file=%E0%A4%A"]).compose === undefined, "a broken address");

// The saved picture can be read by itself.
for (const chosen of [null, 1]) {
  for (const picture of system.pictures) {
    const text = pictureFile(system, picture, chosen, "compose.yaml");
    check(text.startsWith("<svg ") && text.endsWith("</svg>"), "not one drawing");
    for (const word of ["var(", "light-dark(", "class=", "<script", "undefined", "NaN", "url("]) check(!text.includes(word), `${word} in the picture`);
    check(!text.replace('xmlns="http://www.w3.org/2000/svg"', "").includes("http"), "an outside address in the picture");
    for (const part of system.parts) check(text.includes(`>${part.name}<`), `${part.name} is not in the picture`);
  }
}
// A line between two cards that stand above each other leaves and ends at their right side.
const [bent, , end] = curve([100, 0, 190, 40], [100, 200, 190, 40], false);
check(bent[1].d.startsWith("M290 20 C") && end[1].d.startsWith("M290 220 "), `around the side: ${bent[1].d}`);
const odd = structuredCloneOf(system);
odd.parts[0].name = 'a<b>&"c"';
check(pictureFile(odd, odd.pictures[0], null, "x").includes("a&lt;b&gt;&amp;&quot;c&quot;"), "a name is not text");
odd.parts[0].name = "a\u0001\u000b\ufffe\ud800b";
check(pictureFile(odd, odd.pictures[0], null, "x").includes("a\ufffd\ufffd\ufffd\ufffdb"), "a character that no XML may have");

// A use that only the settings show has a dashed line, also when nothing is chosen.
const dashes = (inCode) => {
  const one = structuredCloneOf(system);
  one.pictures[0].lines.forEach((l) => { l.inCode = inCode; });
  return pictureFile(one, one.pictures[0], null, "x").split("stroke-dasharray").length - 1;
};
check(dashes(true) === 0 && dashes(false) === system.pictures[0].lines.length, `dashes: ${dashes(true)} and ${dashes(false)}`);
check(system.pictures[0].lines.some((l) => l.inCode) && system.pictures[0].lines.some((l) => !l.inCode), "all lines are alike");
check(nothingToDraw(["Python", "Docker Compose"]).includes("one service"), "a Compose file with one service");
check(nothingToDraw(["Python"]).includes("No Docker Compose file"), "no Compose file");
function structuredCloneOf(value) { return JSON.parse(JSON.stringify(value)); }

// A long name is cut, a short one is not, and wide letters take more room.
check(cut("cart", 12, 100) === "cart", "a short name was cut");
check(cut("w".repeat(40), 12, 100).endsWith("…"), "a long name was not cut");
check(cut("i".repeat(60), 12, 100).length > cut("m".repeat(60), 12, 100).length, "all letters are as wide");
say("all done");
