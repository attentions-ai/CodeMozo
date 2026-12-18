// The judge for TypeScript and JavaScript: the TypeScript compiler says what each name means.
// It reads the code and never runs or builds it.
//   node judge.js <folder with one folder per repository> <output folder>
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, what it means) and bases.tsv (class, parent). A meaning is file::name,
// "outside" (not in the code read), "value" (a variable or field, not a function or class) or empty
// when the compiler does not know. Several meanings are joined with |.
const ts = require("typescript");
const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(process.argv[2]);
const OUT = process.argv[3];
const SKIP = new Set(["node_modules", ".git", "dist", "build", "coverage", ".next", "out", "bower_components"]);
const SOURCE = /\.(ts|tsx|mts|cts|js|jsx|mjs|cjs)$/;

function files(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.isSymbolicLink()) continue;
    const p = path.join(dir, e.name);
    if (e.isDirectory()) {
      if (!SKIP.has(e.name)) files(p, out);
    } else if (SOURCE.test(e.name) && !e.name.endsWith(".min.js")) out.push(p);
  }
  return out;
}

const rel = (p) => path.relative(ROOT, p).split(path.sep).join("/");
const inside = (p) => p.startsWith(ROOT + "/") && !p.includes("/node_modules/");

// ---------- packages: a package name means a folder of a repository ----------
function packageJsons(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory() && !SKIP.has(e.name) && !e.isSymbolicLink()) packageJsons(p, out);
    else if (e.name === "package.json") out.push(p);
  }
  return out;
}

function entry(dir, pkg) {
  const tried = [];
  for (const field of [pkg.types, pkg.typings, pkg.source, pkg.main, pkg.module]) {
    if (typeof field !== "string") continue;
    const plain = field.replace(/^\.\//, "").replace(/\.d\.ts$|\.js$|\.cjs$|\.mjs$/, "");
    for (const base of [plain, plain.replace(/^(dist|lib|build|out)\//, ""), plain.replace(/^(dist|lib|build|out)\//, "src/")])
      tried.push(base);
  }
  tried.push("index", "src/index", "lib/index");
  for (const base of tried)
    for (const ext of [".ts", ".tsx", ".js", ".mjs", ".cjs", "/index.ts", "/index.js"]) {
      const p = path.join(dir, base + ext);
      if (fs.existsSync(p) && fs.statSync(p).isFile()) return p;
    }
  return null;
}

const repos = fs.readdirSync(ROOT, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort();
const offered = {}; // package name -> { dir, entry }
for (const repo of repos)
  for (const p of packageJsons(path.join(ROOT, repo))) {
    let pkg;
    try { pkg = JSON.parse(fs.readFileSync(p, "utf8")); } catch { continue; }
    if (!pkg.name || offered[pkg.name]) continue;
    const dir = path.dirname(p);
    const e = entry(dir, pkg);
    if (e) offered[pkg.name] = { dir, entry: e };
  }

// ---------- definitions ----------
const isFunctionLike = (n) => n && (ts.isArrowFunction(n) || ts.isFunctionExpression(n));
const atTop = (n) => {
  // A variable of the file itself, also when exported
  const list = n.parent;
  return list && ts.isVariableDeclarationList(list) && list.parent && ts.isVariableStatement(list.parent) &&
    (ts.isSourceFile(list.parent.parent) || ts.isModuleBlock(list.parent.parent));
};

// `exports.a = function`, `module.exports.a = function`, `proto.a = function` at the top of a file
function assignedName(n) {
  if (!ts.isBinaryExpression(n) || n.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return null;
  if (!(isFunctionLike(n.right) || ts.isClassExpression(n.right))) return null;
  if (!ts.isExpressionStatement(n.parent) || !ts.isSourceFile(n.parent.parent)) return null;
  const text = n.left.getText();
  if (text === "module.exports") return n.right.name ? n.right.name.text : "module.exports";
  return text.replace(/^module\.exports\./, "").replace(/^exports\./, "");
}

// The name of a definition, or null for anything else
function ownName(n) {
  if (ts.isClassDeclaration(n) || ts.isClassExpression(n) || ts.isFunctionDeclaration(n) || ts.isInterfaceDeclaration(n) ||
      ts.isEnumDeclaration(n) || ts.isTypeAliasDeclaration(n) || ts.isModuleDeclaration(n)) {
    if (n.name) return n.name.getText();
    if (ts.isClassExpression(n) || !n.parent) return null;
    return ts.isSourceFile(n.parent) ? "default" : null;
  }
  if (ts.isMethodDeclaration(n) || ts.isMethodSignature(n) || ts.isGetAccessor(n) || ts.isSetAccessor(n)) {
    if (ts.isObjectLiteralExpression(n.parent) && !defPath(objectOwner(n.parent))) return null;
    return n.name.getText();
  }
  if (ts.isConstructorDeclaration(n)) return "constructor";
  if (ts.isPropertyDeclaration(n) && isFunctionLike(n.initializer)) return n.name.getText();
  if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name) && atTop(n) &&
      (isFunctionLike(n.initializer) || (n.initializer && ts.isClassExpression(n.initializer)))) return n.name.text;
  if (ts.isPropertyAssignment(n) && isFunctionLike(n.initializer) && defPath(objectOwner(n.parent))) return n.name.getText();
  const a = assignedName(n);
  return a;
}

// The variable that holds an object literal at the top of a file: `export const handlers = {...}`
function objectOwner(obj) {
  const p = obj.parent;
  if (p && ts.isVariableDeclaration(p) && atTop(p) && ts.isIdentifier(p.name)) return p;
  return null;
}

const pathCache = new Map();
function defPath(n) {
  if (!n) return null;
  if (pathCache.has(n)) return pathCache.get(n);
  let own;
  if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name) && atTop(n) && n.initializer && ts.isObjectLiteralExpression(n.initializer)) own = n.name.text;
  else own = ownName(n);
  let out = null;
  if (own) {
    let outer = null;
    for (let p = n.parent; p; p = p.parent) {
      if (ts.isObjectLiteralExpression(p)) { outer = defPath(objectOwner(p)); break; }
      const o = ts.isSourceFile(p) ? null : ownName(p);
      if (o && (ts.isClassLike(p) || ts.isInterfaceDeclaration(p) || ts.isModuleDeclaration(p) || ts.isEnumDeclaration(p))) { outer = defPath(p); break; }
      if (o) { outer = defPath(p); break; }
    }
    out = outer ? outer + "." + own : own;
  }
  pathCache.set(n, out);
  return out;
}

const kindOf = (n) => ts.isClassLike(n) ? "class" : ts.isInterfaceDeclaration(n) ? "interface" : ts.isEnumDeclaration(n) ? "enum" :
  ts.isTypeAliasDeclaration(n) ? "type" : ts.isModuleDeclaration(n) ? "namespace" :
  ts.isVariableDeclaration(n) && n.initializer && ts.isObjectLiteralExpression(n.initializer) ? "object" : "function";

const lineOf = (sf, pos) => sf.getLineAndCharacterOfPosition(pos).line + 1;

// The outermost function around a node, as in the Python scorer: methods count with their class.
function outermost(n) {
  let best = "";
  for (let p = n.parent; p; p = p.parent) {
    if (ts.isSourceFile(p)) break;
    const name = defPath(p);
    if (name && kindOf(p) === "function") best = name;
  }
  return best;
}

// ---------- what a name means ----------
function meaning(checker, node) {
  let sym;
  try { sym = checker.getSymbolAtLocation(node); } catch { return ""; }
  if (!sym) return "";
  if (sym.flags & ts.SymbolFlags.Alias) {
    try { sym = checker.getAliasedSymbol(sym); } catch { return ""; }
    if (!sym || sym.flags & ts.SymbolFlags.Alias || sym.escapedName === "unknown") return "";
  }
  const decls = sym.declarations || [];
  if (!decls.length) return "outside";
  const out = new Set();
  for (const d of decls) {
    const f = d.getSourceFile().fileName;
    if (!inside(f)) { out.add("outside"); continue; }
    if (ts.isSourceFile(d)) { out.add(rel(f) + "::"); continue; }
    const name = defPath(d) || (ts.isBinaryExpression(d.parent) ? defPath(d.parent) : null);
    out.add(name ? rel(f) + "::" + name : "value");
  }
  // A variable that holds a function or a class, as after `const x = require("./x")`: what it holds.
  if (out.size === 1 && out.has("value")) {
    let held = [];
    try {
      const type = checker.getTypeAtLocation(node);
      const sigs = [...type.getCallSignatures(), ...type.getConstructSignatures()];
      held = sigs.map((s) => s.declaration).filter(Boolean);
      if (!held.length && type.symbol && type.symbol.flags & ts.SymbolFlags.Class) held = type.symbol.declarations || [];
    } catch { held = []; }
    const names = new Set();
    for (const d of held) {
      const f = d.getSourceFile().fileName;
      if (!inside(f)) { names.add("outside"); continue; }
      let n = d;
      while (n && !defPath(n) && !ts.isSourceFile(n)) n = ts.isBinaryExpression(n.parent) || ts.isVariableDeclaration(n.parent) || ts.isPropertyAssignment(n.parent) || ts.isPropertyDeclaration(n.parent) ? n.parent : null;
      const name = n && defPath(n);
      names.add(name ? rel(f) + "::" + name : "value");
    }
    if (names.size) return [...names].sort().join("|");
  }
  return [...out].sort().join("|");
}

function refKind(id) {
  let p = id.parent;
  if (ts.isImportSpecifier(p) || ts.isImportClause(p) || ts.isNamespaceImport(p) || ts.isImportEqualsDeclaration(p) || ts.isExportSpecifier(p)) return "import";
  let callee = id;
  if (ts.isPropertyAccessExpression(p) && p.name === id) { callee = p; p = p.parent; }
  while (p && (ts.isNonNullExpression(p) || ts.isParenthesizedExpression(p))) { callee = p; p = p.parent; }
  if (p && ts.isCallExpression(p) && p.expression === callee) return ts.isDecorator(p.parent) ? "call" : "call";
  if (p && ts.isNewExpression(p) && p.expression === callee) return "new";
  if (p && ts.isDecorator(p)) return "call";
  if (p && ts.isTaggedTemplateExpression(p) && p.tag === callee) return "call";
  let q = id.parent;
  while (q && ts.isQualifiedName(q)) q = q.parent;
  if (q && (ts.isTypeReferenceNode(q) || ts.isExpressionWithTypeArguments(q) || ts.isTypeQueryNode(q))) return "type";
  if (q && (ts.isJsxOpeningElement(q) || ts.isJsxSelfClosingElement(q))) return "call";
  return "ref";
}

const isDeclName = (id) => {
  const p = id.parent;
  return p && p.name === id && (ts.isFunctionDeclaration(p) || ts.isClassLike(p) || ts.isMethodDeclaration(p) || ts.isPropertyDeclaration(p) ||
    ts.isVariableDeclaration(p) || ts.isParameter(p) || ts.isInterfaceDeclaration(p) || ts.isEnumDeclaration(p) || ts.isTypeAliasDeclaration(p) ||
    ts.isPropertyAssignment(p) || ts.isMethodSignature(p) || ts.isPropertySignature(p) || ts.isGetAccessor(p) || ts.isSetAccessor(p) ||
    ts.isEnumMember(p) || ts.isModuleDeclaration(p) || ts.isBindingElement(p) || ts.isShorthandPropertyAssignment(p));
};

// ---------- one program per repository ----------
const defs = fs.createWriteStream(path.join(OUT, "defs.tsv"));
const refs = fs.createWriteStream(path.join(OUT, "refs.tsv"));
const bases = fs.createWriteStream(path.join(OUT, "bases.tsv"));
const done = new Set();
const shortNames = new Set();
const all = {};
for (const repo of repos) all[repo] = files(path.join(ROOT, repo));

// The short names of every definition, so that only names that can mean one of them are asked.
for (const repo of repos)
  for (const f of all[repo]) {
    const text = fs.readFileSync(f, "utf8");
    const sf = ts.createSourceFile(f, text, ts.ScriptTarget.Latest, true);
    (function visit(n) { const name = ownName(n); if (name) shortNames.add(name.split(".").pop()); ts.forEachChild(n, visit); })(sf);
  }

for (const repo of repos) {
  const dir = path.join(ROOT, repo);
  let options = {};
  const config = path.join(dir, "tsconfig.json");
  if (fs.existsSync(config)) {
    const read = ts.readConfigFile(config, ts.sys.readFile);
    if (!read.error) options = ts.parseJsonConfigFileContent(read.config, ts.sys, dir).options;
  }
  const paths = {};
  for (const [name, p] of Object.entries(offered)) {
    paths[name] = [p.entry];
    paths[name + "/*"] = [p.dir + "/*"];
  }
  Object.assign(paths, options.paths || {});
  options = { ...options, paths, noEmit: true, allowJs: true, checkJs: false, skipLibCheck: true, types: [], maxNodeModuleJsDepth: 0,
    ignoreDeprecations: "6.0", noResolve: false, composite: false, incremental: false, declaration: false, rootDir: undefined };
  if (!options.moduleResolution || options.moduleResolution === ts.ModuleResolutionKind.Classic) options.moduleResolution = ts.ModuleResolutionKind.Bundler;
  if (options.moduleResolution === ts.ModuleResolutionKind.Bundler && (!options.module || options.module < ts.ModuleKind.ES2015)) options.module = ts.ModuleKind.ESNext;
  const program = ts.createProgram(all[repo], options);
  const checker = program.getTypeChecker();
  for (const f of all[repo]) {
    const sf = program.getSourceFile(f);
    if (!sf || done.has(f)) continue;
    done.add(f);
    const file = rel(f);
    (function visit(n) {
      const name = defPath(n);
      if (name && (ownName(n) || kindOf(n) === "object")) {
        const at = n.name ? n.name.getStart(sf) : n.getStart(sf);
        defs.write([file, name, kindOf(n), lineOf(sf, at), lineOf(sf, n.getStart(sf)), lineOf(sf, n.end)].join("\t") + "\n");
        if (ts.isClassLike(n) || ts.isInterfaceDeclaration(n))
          for (const h of n.heritageClauses || [])
            for (const t of h.types) {
              const m = meaning(checker, ts.isPropertyAccessExpression(t.expression) ? t.expression.name : t.expression);
              for (const one of m.split("|")) if (one.includes("::")) bases.write(file + "::" + name + "\t" + one + "\n");
            }
      }
      if ((ts.isIdentifier(n) || ts.isPrivateIdentifier(n)) && shortNames.has(n.text) && !isDeclName(n)) {
        const pos = sf.getLineAndCharacterOfPosition(n.getStart(sf));
        refs.write([file, pos.line + 1, pos.character, n.text, refKind(n), outermost(n), meaning(checker, n)].join("\t") + "\n");
      }
      ts.forEachChild(n, visit);
    })(sf);
  }
  process.stderr.write(`${repo}: ${all[repo].length} files\n`);
}
defs.end(); refs.end(); bases.end();
