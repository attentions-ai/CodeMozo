//! Walks every file once, works out what each value is, and records a link for each use.

use crate::ask::Answers;
use crate::facts::*;
use crate::map::*;
use crate::names::*;
use crate::lang::python::last_name;
use crate::text::{Piece, Text};
use crate::types::*;
use crate::web::{Send, Traffic};
use crate::world::{FileId, Lang, World};
use std::collections::BTreeSet;
use crate::fast::{HashMap, HashSet};
use std::rc::Rc;

mod hidden;
mod keeping;
mod posting;
mod sending;
use keeping::*;
pub use sending::PAGE_ADDRESS;
use sending::*;

/// Code that calls code that calls code: following it needs a deep stack.
const STACK: usize = 1 << 30;
const MOST_ROUNDS: usize = 6;
/// The method name of a Kotlin getter that Java calls, as `getName()` for `name`
const GETTER: &str = "get!";

/// Values that callers give to a parameter, by function and name
type Passed = HashMap<(SymId, String), Val>;

/// What a method of a list or a map gives the function passed to it, as a language says
type ItemsOf = fn(container: &Ty, name: &str) -> Option<Vec<Val>>;

fn same_types(a: &Passed, b: &Passed) -> bool {
    let types = |v: &Val| v.iter().map(|alt| alt.ty.clone()).collect::<Vec<_>>();
    a.len() == b.len() && a.iter().all(|(key, val)| b.get(key).is_some_and(|other| types(val) == types(other)))
}

/// `answers` says where addresses go that are not in the code.
pub fn link(world: &World, answers: &Answers) -> anyhow::Result<Map> {
    // With `CODEMOZO_FULL_ROUNDS` set, every round reads every file, as a check of the quick way.
    let quick = std::env::var_os("CODEMOZO_FULL_ROUNDS").is_none_or(|v| v.is_empty());
    link_as(world, answers, MOST_ROUNDS, quick)
}

/// Links, and reads the code at most `most` times. The tests use it to see that one more round
/// gives the same map.
pub fn link_in(world: &World, answers: &Answers, most: usize) -> anyhow::Result<Map> {
    link_as(world, answers, most, true)
}

/// Links as `link_in` does. With `quick`, a round after the first reads only the files whose
/// links depend on a parameter that got something new, and keeps what the others gave. Without
/// it every round reads every file. Both give the same map.
pub fn link_as(world: &World, answers: &Answers, most: usize, quick: bool) -> anyhow::Result<Map> {
    Ok(link_and_count(world, answers, most, quick)?.0)
}

/// Links, and says how many files each round read.
pub fn link_and_count(world: &World, answers: &Answers, most: usize, quick: bool) -> anyhow::Result<(Map, Vec<usize>)> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, || {
            let names = Names::new(world);
            crate::timing::step("names");
            // A parameter without a type hint is what its callers pass. Knowing one can settle
            // the next, so read the code again until nothing new is learned.
            let mut passed = HashMap::default();
            let mut linker = Linker::new(&names, HashMap::default());
            let mut counts = Vec::new();
            for round in 1.. {
                counts.push(linker.read());
                if crate::timing::wanted() {
                    eprintln!("     read {} of {} files", counts[counts.len() - 1], names.modules.len());
                }
                crate::timing::step("link, one round");
                let more = std::mem::take(&mut linker.passing);
                if round >= most || same_types(&more, &passed) {
                    return (linker.finish(answers), counts);
                }
                let types = |v: &Val| v.iter().map(|alt| alt.ty.clone()).collect::<Vec<_>>();
                let changed: HashSet<(SymId, &str)> = more
                    .iter()
                    .filter(|(key, val)| !passed.get(*key).is_some_and(|old| types(old) == types(val)))
                    .map(|(key, _)| (key.0, key.1.as_str()))
                    .collect();
                let (again, touched) = linker.files_that_depend_on(&changed);
                // The classes above a class are worked out when the linker is made, and more is made
                // from them. When one of them depends on a parameter, all is made and read again.
                let deep = touched.iter().any(|memo| matches!(memo, Memo::Order(_) | Memo::Superclass(_) | Memo::Extended(_)));
                if quick && !deep {
                    // What was worked out, and does not depend on those parameters, is kept as it
                    // is: worked out again from another file, it can come out another way.
                    linker.forget(&touched);
                    linker.again = Some(again);
                    linker.passed = more.clone();
                    linker.passing = more.clone();
                } else {
                    linker = Linker::new(&names, more.clone());
                }
                passed = more;
            }
            unreachable!("the rounds end in the loop")
        })?;
        thread.join().map_err(|_| anyhow::anyhow!("the linker stopped early"))
    })
}

/// What reading one file found. It is kept for each file apart, so that a file that a later round
/// does not read keeps what it gave.
#[derive(Default)]
struct FileFound {
    links: HashMap<(SymId, SymId, LinkKind, Line), Link>,
    unresolved: HashSet<Unresolved>,
    named_later: Vec<Unresolved>,
    traffic: Traffic,
    reads: BTreeSet<crate::settings::Read>,
    kept: crate::responses::Kept,
    posts: crate::queues::Posts,
}

/// A thing that the linker works out once in a round and remembers
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Memo {
    Order(SymId),
    Superclass(SymId),
    Extended(SymId),
    Attrs(SymId),
    Returned(SymId, Option<SymId>, Option<usize>),
    Variable(SymId),
    Receiver(SymId),
    OutsideReceivers(SymId),
    Sends(SymId, Option<SymId>),
    SettingParams(SymId),
}

/// What the linker asked for while it read a file or worked out one thing: the parameters whose
/// callers it wanted to know, and the things it remembers. Between two rounds only what callers
/// pass changes, so this says whether a later round can give something else.
#[derive(Default, Clone)]
struct Asked<'a> {
    params: HashSet<(SymId, &'a str)>,
    memos: HashSet<Memo>,
    /// The routers that were made on the way. Whoever uses the remembered thing makes them too.
    routers: Routers,
}

/// Routers in the order in which they were made, each of them once: things that use each other
/// would else keep twice as many at every step.
#[derive(Default, Clone)]
struct Routers {
    list: Vec<Rc<Router>>,
    known: HashSet<Rc<Router>>,
}

impl Routers {
    fn add(&mut self, router: &Rc<Router>) {
        if self.known.insert(router.clone()) {
            self.list.push(router.clone());
        }
    }
}

/// A router or an app that was made: where, whether it is an app, its prefixes, whether it is of
/// Flask, and whether it serves under another host name
type Router = (crate::text::Site, bool, Vec<Text>, bool, bool);

/// How an expression is used, which decides the kind of link.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// As a value
    Use,
    /// `this(...)`
    Callee,
    /// `this.name` or `this[key]`
    Base,
}

#[derive(Clone)]
enum Slot {
    Value(Val),
    /// A function, a class or an import inside a function
    Bound(Vec<Found>),
}

/// A value that its copies share until one of them changes it. Code inside a function sees the
/// names of the functions around it, so a copy of every name was made for each function written
/// inside another; now a copy is only made when a name is set.
#[derive(Default)]
struct Shared<T>(Rc<T>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(Rc::clone(&self.0))
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Rc::make_mut(&mut self.0)
    }
}

impl<T: Clone> Shared<T> {
    fn take(self) -> T {
        Rc::unwrap_or_clone(self.0)
    }
}

#[derive(Clone, Default)]
struct Layer {
    slots: Shared<HashMap<String, Slot>>,
    locals: Rc<HashSet<String>>,
    /// What TypeScript code declares a name to be, as in `let app: App`. A later value does not change it.
    declared: Shared<HashMap<String, Val>>,
    /// C#, Java and Go: what the function set a field or an outer name to. A later read there gets it.
    narrowed: Shared<HashMap<String, Val>>,
    /// Kotlin: the layer's `this` is a receiver, whose members its code names without `this`: an
    /// extension function's, or a lambda's as in `ship.apply { sail() }`
    receiver: bool,
}

/// Calls that say how two tables belong together. They name the other class, but do not run it.
const RELATIONS: [&str; 3] = ["sqlmodel.Relationship", "sqlalchemy.orm.relationship", "sqlalchemy.orm.Relationship"];

/// A setting that a function reads by the name one of its parameters brings: the parameter, and
/// where the name is read, from this function inward
#[derive(Debug, Clone)]
struct ParamRead {
    param: String,
    at: Vec<(FileId, Line)>,
}

#[derive(Clone)]
struct Env<'a> {
    file: FileId,
    /// The symbol that gets the links
    from: SymId,
    /// The class whose code this is
    class: Option<SymId>,
    /// The class of `self`, which can be a subclass of `class`
    object: Option<SymId>,
    /// Set while reading statements directly inside a class
    class_body: Option<SymId>,
    /// Ruby: set inside a block written in the code of a class, as `it "sails" do ... end`.
    /// The block may run on the class or on an object of it.
    ruby_block: Option<SymId>,
    self_name: Option<&'a str>,
    layers: Vec<Layer>,
    /// This code runs while the file is being loaded, so a name means what it got further up.
    loading: bool,
    emit: bool,
    given: Val,
    yielded: Val,
    /// Values set on `self`
    attrs: Shared<HashMap<String, Val>>,
    /// Functions inside this function, read after the rest of it
    waiting: Vec<(SymId, &'a Function)>,
    /// Everything each name of this function ever held, for the functions inside it
    ever: Shared<HashMap<String, Slot>>,
    /// Set while looking for web calls. Working out a value must not start another search.
    follows_web: bool,
    /// Set while reading a field that only says how two tables belong together
    relation: bool,
    /// Web calls that only the callers of this function complete
    sends: Vec<Send>,
    /// Settings that this function reads by the name a parameter brings, and where
    setting_params: Vec<ParamRead>,
    /// C#: what the parameters of the next function written in an argument get, as `i` in
    /// `items.Where(i => i.Ok)`
    lambda: Vec<Val>,
    /// Kotlin: what the next function written in an argument gets as `this`, as the ship in
    /// `ship.apply { ... }`
    receiver: Option<Val>,
    /// C#: reading a type, where a name is never a local or a member, as `Barge` in
    /// `record Tide(Barge Barge)`
    typing: bool,
    /// PowerBuilder: the number of arguments of the call whose function is being read. A control
    /// whose function of that name takes others is passed over for the window around it.
    calling: Option<usize>,
}

struct Order {
    classes: Vec<SymId>,
    /// Some parent class was not read, so a missing method may be there.
    outside: bool,
    /// The parents outside the code that the class or a class above it names, as `Sequence`
    outside_parents: Vec<String>,
    /// Parents that may each be the one the code names, as a PowerBuilder object that two
    /// libraries hold. A method found in one of them may be in the other instead.
    choices: Vec<SymId>,
}

struct Linker<'a> {
    n: &'a Names<'a>,
    links: HashMap<(SymId, SymId, LinkKind, Line), Link>,
    unresolved: HashSet<Unresolved>,
    /// The uses whose name is made when the code runs, as `bolt.send(name)`
    named_later: Vec<Unresolved>,
    /// What each function gives back, for an object of a class, and in C# and Java for a number
    /// of arguments, which picks the overloads
    returns: HashMap<(SymId, Option<SymId>, Option<usize>), Option<Val>>,
    values: HashMap<SymId, Option<Val>>,
    attrs: HashMap<SymId, Rc<HashMap<String, Val>>>,
    orders: HashMap<SymId, Rc<Order>>,
    /// Ruby: the modules that each class extends
    extends: HashMap<SymId, Rc<Vec<SymId>>>,
    /// Ruby: the parent class of each class
    superclasses: HashMap<SymId, Option<SymId>>,
    children: HashMap<SymId, Vec<SymId>>,
    aliases: HashSet<SymId>,
    /// What the round before found
    passed: Passed,
    passing: Passed,
    /// What is being read or worked out now, the innermost last
    asking: Vec<Asked<'a>>,
    /// What each remembered thing asked for
    asked: HashMap<Memo, Asked<'a>>,
    /// What reading each file asked for
    asked_by_file: Vec<Asked<'a>>,
    /// What each file passed to parameters in this round, or in the last round that read it
    passing_by_file: Vec<Passed>,
    /// The files that this round reads. Without it, all of them.
    again: Option<Vec<bool>>,
    /// What each file gave in this round, or in the last round that read it
    found_by_file: Vec<FileFound>,
    /// The classes whose fields are being worked out now
    making_attrs: Vec<SymId>,
    /// The apps and blueprints of Flask that this round has seen, in any file
    flask_seen: HashSet<crate::text::Site>,
    sends: HashMap<(SymId, Option<SymId>), Rc<Vec<Send>>>,
    /// For each function, the settings it reads by the name a parameter brings
    setting_params: HashMap<SymId, Rc<Vec<ParamRead>>>,
    traffic: Traffic,
    /// Code that reads a setting by its name
    reads: BTreeSet<crate::settings::Read>,
    /// C#: the type that each extension method extends
    receivers: HashMap<SymId, Val>,
    /// The names of the types outside the code that each extension method extends
    outside_receivers: HashMap<SymId, Rc<Vec<String>>>,
    /// Rust: the traits that a type outside the code has, each with the names of those types: as
    /// `[]` for `impl ByteSlice for [u8]`, `u32` for `impl U32 for u32`, and nothing for
    /// `impl<T: Read> BufReadExt for T`, which every type of a kind has
    outside_traits: HashMap<SymId, Vec<&'a str>>,
    /// What the pages keep of the answers of web calls, and where they read it
    kept: crate::responses::Kept,
    /// The tasks, topics and queues that the code names by text
    posts: crate::queues::Posts,
}

/// Whether two names of types outside the code name one type: the same name, or one of them the
/// full name of the other, as `XCTest.XCTestCase` and `XCTestCase`
fn same_outside(a: &str, b: &str) -> bool {
    a == b || a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.')) || b.strip_suffix(a).is_some_and(|rest| rest.ends_with('.'))
}

/// C#: ``Result`1`` is `Result<T>`, which the code names `Result`.
fn plain_name(name: &str) -> &str {
    name.split('`').next().unwrap_or(name)
}

/// Parent classes that add no methods of their own worth asking about
const PLAIN_PARENTS: [&str; 8] = ["object", "ABC", "Protocol", "Generic", "Enum", "IntEnum", "StrEnum", "str"];

impl<'a> Linker<'a> {
    fn new(n: &'a Names<'a>, passed: Passed) -> Self {
        let mut linker = Linker {
            n,
            links: HashMap::default(),
            unresolved: HashSet::default(),
            named_later: Vec::new(),
            returns: HashMap::default(),
            values: HashMap::default(),
            attrs: HashMap::default(),
            orders: HashMap::default(),
            extends: HashMap::default(),
            superclasses: HashMap::default(),
            children: HashMap::default(),
            aliases: HashSet::default(),
            // What a round learns is added to what the rounds before learned, and nothing is
            // taken away. A value can be only so many things, and with a new start in each round
            // the first that arrive, which are kept, were others in each round: the rounds never
            // ended, and the map depended on their number.
            passing: passed.clone(),
            passed,
            asking: Vec::new(),
            asked: HashMap::default(),
            asked_by_file: Vec::new(),
            passing_by_file: Vec::new(),
            again: None,
            found_by_file: Vec::new(),
            flask_seen: HashSet::default(),
            making_attrs: Vec::new(),
            sends: HashMap::default(),
            setting_params: HashMap::default(),
            receivers: HashMap::default(),
            outside_receivers: HashMap::default(),
            traffic: Traffic::default(),
            reads: BTreeSet::new(),
            outside_traits: HashMap::default(),
            kept: crate::responses::Kept::default(),
            posts: crate::queues::Posts::default(),
        };
        let methods = |c: &Class| c.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(m) if m == "methods"));
        for class in (0..n.symbols.len()).filter(|s| n.symbols[*s].kind == Kind::Class) {
            let order = linker.order(class);
            for parent in order.classes.iter().skip(1) {
                linker.children.entry(*parent).or_default().push(class);
            }
            // Rust: the methods of an `impl` block for a type that no class of the code is
            let outside = n.world.files[n.symbols[class].file].lang == Lang::Rust
                && n.symbols[class].defs.iter().any(|d| matches!(d, Def::Class(c) if methods(c)))
                && n.parts_of(class).is_empty();
            if outside {
                for t in order.classes.iter().skip(1) {
                    linker.outside_traits.entry(*t).or_default().push(n.symbols[class].name());
                }
            }
        }
        linker
    }

    /// Starts to note what working out one thing asks for.
    fn begin(&mut self) {
        self.asking.push(Asked::default());
    }

    /// Keeps what working out `memo` asked for, and notes that the code around it used `memo`.
    fn end(&mut self, memo: Memo) {
        let asked = self.asking.pop().unwrap_or_default();
        if let Some(now) = self.asking.last_mut() {
            now.memos.insert(memo);
            asked.routers.list.iter().for_each(|r| now.routers.add(r));
        }
        self.asked.insert(memo, asked);
    }

    /// Notes that what is being read now used a remembered thing, and makes the routers that
    /// working it out made.
    fn uses(&mut self, memo: Memo) {
        let routers = self.asked.get(&memo).map(|asked| asked.routers.list.clone()).unwrap_or_default();
        for router in &routers {
            self.put_router(router);
        }
        if let Some(now) = self.asking.last_mut() {
            now.memos.insert(memo);
            routers.iter().for_each(|r| now.routers.add(r));
        }
    }

    /// Records a router. The first one that is recorded for a place stays.
    fn put_router(&mut self, (site, is_app, prefix, flask, hosted): &Router) {
        self.traffic.routers.entry(*site).or_insert((*is_app, prefix.clone()));
        if *flask {
            self.traffic.flask.insert(*site);
            self.flask_seen.insert(*site);
            if *hosted {
                self.traffic.hosted.insert(*site);
            }
        }
    }

    /// Records a router that the code makes here.
    fn new_router_at(&mut self, router: Router) {
        self.put_router(&router);
        if let Some(now) = self.asking.last_mut() {
            now.routers.add(&Rc::new(router));
        }
    }

    /// Forgets what was worked out and depends on a parameter that got something new.
    fn forget(&mut self, touched: &HashSet<Memo>) {
        for memo in touched {
            match *memo {
                Memo::Order(class) => drop(self.orders.remove(&class)),
                Memo::Superclass(class) => drop(self.superclasses.remove(&class)),
                Memo::Extended(class) => drop(self.extends.remove(&class)),
                Memo::Attrs(class) => drop(self.attrs.remove(&class)),
                Memo::Returned(function, object, count) => drop(self.returns.remove(&(function, object, count))),
                Memo::Variable(symbol) => drop(self.values.remove(&symbol)),
                Memo::Receiver(method) => drop(self.receivers.remove(&method)),
                Memo::OutsideReceivers(method) => drop(self.outside_receivers.remove(&method)),
                Memo::Sends(function, object) => drop(self.sends.remove(&(function, object))),
                Memo::SettingParams(function) => drop(self.setting_params.remove(&function)),
            }
            self.asked.remove(memo);
        }
    }

    /// The files that a round after this one can read differently, when the parameters in
    /// `changed` got something new: those that asked for one of them, or used a remembered thing
    /// that did, however far down. With them, those remembered things.
    fn files_that_depend_on(&self, changed: &HashSet<(SymId, &str)>) -> (Vec<bool>, HashSet<Memo>) {
        let asks = |asked: &Asked| asked.params.iter().any(|p| changed.contains(p));
        let mut users: HashMap<Memo, Vec<Memo>> = HashMap::default();
        let mut touched: HashSet<Memo> = HashSet::default();
        let mut next = Vec::new();
        for (memo, asked) in &self.asked {
            for used in &asked.memos {
                users.entry(*used).or_default().push(*memo);
            }
            if asks(asked) && touched.insert(*memo) {
                next.push(*memo);
            }
        }
        while let Some(memo) = next.pop() {
            for user in users.get(&memo).into_iter().flatten() {
                if touched.insert(*user) {
                    next.push(*user);
                }
            }
        }
        let depends = |asked: &Asked| asks(asked) || asked.memos.iter().any(|m| touched.contains(m));
        (self.asked_by_file.iter().map(depends).collect(), touched)
    }

    /// Reads the files of this round, and says how many they were.
    fn read(&mut self) -> usize {
        let n = self.n;
        self.asked_by_file.resize_with(n.modules.len(), Asked::default);
        self.passing_by_file.resize_with(n.modules.len(), Passed::default);
        self.found_by_file.resize_with(n.modules.len(), FileFound::default);
        let mut count = 0;
        for (file, &module) in n.modules.iter().enumerate() {
            if self.again.as_ref().is_some_and(|again| !again[file]) {
                continue;
            }
            count += 1;
            let mut env = self.env(file, module);
            env.emit = true;
            env.follows_web = true;
            self.asking.push(Asked::default());
            // What this file passes and gives is kept apart, so that a later round can keep it.
            let others = std::mem::take(&mut self.passing);
            self.block(&n.world.files[file].module.body, &mut env);
            self.passing_by_file[file] = std::mem::replace(&mut self.passing, others);
            self.asked_by_file[file] = self.asking.pop().unwrap_or_default();
            self.found_by_file[file] = self.take_found();
        }
        // A value keeps the first things that arrive, so the files are put together in their order.
        for file in 0..self.passing_by_file.len() {
            for (key, val) in &self.passing_by_file[file] {
                merge(self.passing.entry(key.clone()).or_default(), val.clone());
            }
        }
        count
    }

    /// What was found since the last call
    fn take_found(&mut self) -> FileFound {
        FileFound {
            links: std::mem::take(&mut self.links),
            unresolved: std::mem::take(&mut self.unresolved),
            named_later: std::mem::take(&mut self.named_later),
            traffic: std::mem::take(&mut self.traffic),
            reads: std::mem::take(&mut self.reads),
            kept: std::mem::take(&mut self.kept),
            posts: std::mem::take(&mut self.posts),
        }
    }

    /// Puts together what the files gave, in the order of the files, as reading them one after
    /// the other does: where two files say the same thing, the first one is kept.
    fn put_together(&mut self) {
        for found in std::mem::take(&mut self.found_by_file) {
            for (key, link) in found.links {
                let likely = link.likely;
                let old = self.links.entry(key).or_insert_with(|| link.clone());
                if old.likely && !likely {
                    *old = link;
                }
            }
            self.unresolved.extend(found.unresolved);
            self.named_later.extend(found.named_later);
            self.reads.extend(found.reads);
            self.kept.reads.extend(found.kept.reads);
            for (site, stores) in found.kept.stores {
                self.kept.stores.entry(site).or_default().extend(stores);
            }
            for (site, handed) in found.kept.handed {
                self.kept.handed.entry(site).or_default().extend(handed);
            }
            for (site, classes) in found.kept.typed {
                self.kept.typed.entry(site).or_insert(classes);
            }
            for sent in found.posts.sent {
                self.posts.send(sent);
            }
            for heard in found.posts.heard {
                self.posts.hear(heard);
            }
            self.posts.unclear.extend(found.posts.unclear);
            let traffic = found.traffic;
            for ask in traffic.asks {
                if !self.traffic.asks.contains(&ask) {
                    self.traffic.asks.push(ask);
                }
            }
            self.traffic.waiting.extend(traffic.waiting);
            self.traffic.reached.extend(traffic.reached);
            for (key, texts) in traffic.given {
                let known = self.traffic.given.entry(key).or_default();
                for text in texts {
                    if !known.contains(&text) && known.len() < sending::MOST_SENDS {
                        known.push(text);
                    }
                }
            }
            for (site, router) in traffic.routers {
                self.traffic.routers.entry(site).or_insert(router);
            }
            self.traffic.flask.extend(traffic.flask);
            self.traffic.hosted.extend(traffic.hosted);
            self.traffic.entries.extend(traffic.entries);
            for call in traffic.made {
                if !self.traffic.made.contains(&call) {
                    self.traffic.made.push(call);
                }
            }
        }
        let (links, unclear) = crate::lang::shallow::link(self.n);
        for l in links {
            self.links.entry((l.from, l.to, l.kind, l.line)).or_insert(l);
        }
        self.unresolved.extend(unclear);
    }

    fn finish(mut self, answers: &Answers) -> Map {
        let n = self.n;
        self.put_together();
        let is_test = |symbol: SymId| n.world.files[n.symbols[symbol].file].is_test;
        // Real code never calls a method that only a test has.
        let mut methods: HashSet<(&str, bool)> = HashSet::default();
        for (id, s) in n.symbols.iter().enumerate().filter(|(_, s)| s.kind == Kind::Method) {
            methods.insert((s.name(), is_test(id)));
        }
        let known = |name: &str, in_test: bool| methods.contains(&(name, false)) || in_test && methods.contains(&(name, true));
        let mut reads = std::mem::take(&mut self.reads);
        reads.extend(self.settings_classes());
        reads.extend(self.spring_classes());
        let settings = crate::settings::follow(n, &reads, n.world.files.len(), n.symbols.len());
        let (services, mut service_uses) = crate::services::follow(n, &settings, n.world.files.len());
        crate::timing::step("settings");
        let files = n.world.files.len() + settings.files.len();
        let web = crate::web::follow(n, &self.traffic, answers, &settings.addresses, &settings.set, &settings.operations, files);
        crate::timing::step("web calls");
        // What the functions at both ends of a web call give back: the route's answer, and what
        // the caller reads it as
        let mut ends: std::collections::BTreeSet<SymId> = web.links.iter().flat_map(|l| [l.from, l.to]).collect();
        ends.extend(web.unresolved.iter().filter(|u| !u.maybe.is_empty()).flat_map(|u| std::iter::once(u.from).chain(u.maybe.iter().copied())));
        let gives: HashMap<SymId, Val> = ends
            .into_iter()
            .filter(|&f| matches!(n.symbols[f].kind, Kind::Function | Kind::Method))
            .map(|f| (f, self.returned(f, n.symbols[f].parent.filter(|p| n.symbols[*p].kind == Kind::Class))))
            .collect();
        // Go: a part of a type that only holds methods stands for the type.
        let is_part = |s: SymId| n.symbols[s].defs.iter().any(|d| matches!(d, Def::Class(c) if c.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(m) if m == "methods"))));
        let mut part_of: HashMap<SymId, SymId> = (0..n.symbols.len())
            .filter(|s| n.symbols[*s].kind == Kind::Class && is_part(*s))
            .filter_map(|s| n.parts_of(s).iter().copied().find(|p| !is_part(*p)).map(|real| (s, real)))
            .collect();
        // Ruby: a class that many files open is in the map once, in the first of them.
        part_of.extend(n.ruby_homes());
        // C: a declaration in a header stands for the function that defines it.
        part_of.extend(n.c_homes());
        // Rust: a module written inside a file is in the map as a part of that file.
        let mut whole: HashMap<(usize, &str), FileId> = HashMap::default();
        for (id, f) in n.world.files.iter().enumerate().filter(|(_, f)| f.within.is_empty()) {
            whole.insert((f.repo, f.path.as_str()), id);
        }
        let file_of: Vec<FileId> = n
            .world
            .files
            .iter()
            .enumerate()
            .map(|(id, f)| if f.within.is_empty() { id } else { whole.get(&(f.repo, f.path.as_str())).copied().unwrap_or(id) })
            .collect();
        for (id, &to) in file_of.iter().enumerate().filter(|(id, to)| *id != **to) {
            part_of.insert(n.modules[id], n.modules[to]);
        }
        let out_file = |f: FileId| file_of.get(f).copied().unwrap_or(f);
        for (file, _) in service_uses.iter_mut().filter_map(|u| u.read_at.as_mut()) {
            *file = out_file(*file);
        }
        let real = |s: SymId| part_of.get(&s).copied().unwrap_or(s);
        let mut links: Vec<Link> = self.links.into_values().chain(web.links).collect();
        let (fields, maybe_fields) = crate::responses::follow(n, &links, &web.unresolved, &gives, &self.kept);
        links.extend(fields);
        crate::timing::step("fields of answers");
        let tables = crate::tables::follow(n, &links, answers);
        links.extend(tables.links);
        crate::timing::step("tables");
        links.extend(settings.links);
        links.extend(web.contracts);
        let rpcs = crate::rpc::follow(n, &links, &settings.shapes);
        links.extend(rpcs);
        let queues = crate::queues::follow(n, &self.posts);
        links.extend(queues.links);
        // GraphQL: the functions that answer the fields of a schema. The documents that ask for
        // the fields are no code, so their links are added after the links of the code are placed.
        let graphql = crate::graphql::follow(n, &settings.shapes, &settings.asks);
        links.extend(graphql.served);
        crate::timing::step("contracts");
        // The map keeps no part of a class. One in another file, as Rust's `impl Knot for
        // crate::Hull`, gives its own links to its file, which has their lines.
        let from_of = |s: SymId| match out_file(n.symbols[s].file) == out_file(n.symbols[real(s)].file) {
            true => real(s),
            false => real(n.modules[n.symbols[s].file]),
        };
        for l in &mut links {
            (l.from, l.to) = (from_of(l.from), real(l.to));
            l.proof.iter_mut().for_each(|step| step.file = out_file(step.file));
        }
        // The commands of config files, and the files of the code that they start
        let runs = crate::runs::follow(n, n.world.files.len(), n.symbols.len() + settings.symbols.len(), &settings.services);
        links.extend(runs.links);
        // The packages that manifests name, and the lines that ask for them
        let packages = crate::packages::follow(n, n.world.files.len(), n.symbols.len() + settings.symbols.len() + runs.symbols.len());
        links.extend(packages.links);
        links.extend(graphql.asked);
        crate::timing::step("commands");
        // `use super::*` in a module written inside a file is the file's use of itself.
        links.retain(|l| l.from != l.to);
        // Two uses on one line can reach one symbol in two ways, as a class by its name and by
        // `[self class]`. The link keeps the surer proof, then the shorter one, so that the same
        // code gives the same map each time it is read.
        let steps = |l: &Link| l.proof.iter().map(|s| (s.file, s.line, s.what)).collect::<Vec<_>>();
        links.sort_by(|a, b| {
            (a.from, a.line, a.kind, a.to, a.likely, a.proof.len())
                .cmp(&(b.from, b.line, b.kind, b.to, b.likely, b.proof.len()))
                .then_with(|| steps(a).cmp(&steps(b)))
        });
        links.dedup_by_key(|l| (l.from, l.line, l.kind, l.to));
        let mut unresolved: Vec<Unresolved> = self
            .unresolved
            .into_iter()
            .filter(|u| u.why.starts_with("import") || crate::lang::shallow::kept(&u.why) || known(&u.name, is_test(u.from)))
            .chain(std::mem::take(&mut self.named_later))
            .chain(web.unresolved)
            .chain(maybe_fields)
            .chain(tables.unresolved)
            .chain(queues.unresolved)
            .collect();
        unresolved.iter_mut().for_each(|u| u.from = from_of(u.from));
        unresolved.extend(runs.unresolved);
        unresolved.extend(packages.unresolved);
        unresolved.sort_by(|a, b| (a.from, a.line, &a.name, &a.why).cmp(&(b.from, b.line, &b.name, &b.why)));
        crate::timing::step("sorting");
        let mut notes = crate::search::notes(n, &self.traffic);
        notes.iter_mut().for_each(|note| note.symbol = real(note.symbol));
        notes.sort();
        notes.dedup();
        Map {
            services,
            service_uses,
            repos: n.world.repos.iter().map(|r| r.name.clone()).collect(),
            files: n
                .world
                .files
                .iter()
                .map(|f| MapFile { repo: f.repo, path: f.path.clone(), is_test: f.is_test, has_errors: f.module.has_errors, part: !f.within.is_empty(), kind: f.lang.spec().name })
                .chain(settings.files)
                .chain(web.files)
                .collect(),
            symbols: n
                .symbols
                .iter()
                .enumerate()
                .map(|(id, s)| MapSymbol {
                    file: out_file(s.file),
                    qual: s.qual.clone(),
                    kind: s.kind,
                    line: s.line,
                    end: s.end,
                    parent: s.parent.map(real),
                    part_of: part_of.get(&id).copied(),
                    test: !n.world.files[out_file(s.file)].is_test && (n.world.files[s.file].is_test || n.in_test_function(id)),
                })
                .chain(settings.symbols)
                .chain(runs.symbols)
                .chain(packages.symbols)
                .collect(),
            links,
            unresolved,
            questions: web.questions.into_iter().chain(tables.questions).collect(),
            aliases: tables.aliases.into_iter().map(|(s, name)| (real(s), name)).collect(),
            notes,
            roots: n.world.roots.clone(),
            sources: n.world.sources.clone(),
            asked: None,
        }
    }

    /// An empty place to read code in. It records nothing until `emit` is set.
    fn env(&self, file: FileId, from: SymId) -> Env<'a> {
        let symbols = &self.n.symbols;
        let mut around = std::iter::successors(symbols[from].parent, |s| symbols[*s].parent);
        Env {
            file,
            from,
            class: None,
            object: None,
            class_body: None,
            ruby_block: None,
            self_name: None,
            layers: Vec::new(),
            // A TypeScript file defines its functions before any of its code runs.
            loading: self.n.world.files[file].lang == Lang::Python
                && !around.any(|s| matches!(symbols[s].kind, Kind::Function | Kind::Method)),
            emit: false,
            given: Vec::new(),
            yielded: Vec::new(),
            attrs: Shared::default(),
            waiting: Vec::new(),
            ever: Shared::default(),
            follows_web: false,
            relation: false,
            sends: Vec::new(),
            setting_params: Vec::new(),
            lambda: Vec::new(),
            receiver: None,
            typing: false,
            calling: None,
        }
    }

    // ---------- recording ----------

    fn emit(&mut self, env: &Env<'a>, to: SymId, kind: LinkKind, line: Line, likely: bool, why: &[Step]) {
        // Line 0 is code that another file gives, and the links are that file's.
        if !env.emit || env.from == to || line == 0 {
            return;
        }
        let is_relation = env.relation && kind == LinkKind::Ref && self.n.symbols[to].kind == Kind::Class;
        let kind = if is_relation { LinkKind::Relation } else { kind };
        let mut proof = vec![Step { file: env.file, line, what: "used here" }];
        for step in why {
            if !proof.iter().any(|p| (p.file, p.line) == (step.file, step.line)) {
                proof.push(step.clone());
            }
        }
        let link = Link { from: env.from, to, kind, line, likely, proof };
        let old = self.links.entry((env.from, to, kind, line)).or_insert_with(|| link.clone());
        if old.likely && !likely {
            *old = link;
        }
    }

    fn unclear(&mut self, env: &Env<'a>, line: Line, name: &str, why: String) {
        if env.emit && line != 0 && !name.starts_with("__") {
            self.unresolved.insert(Unresolved { from: env.from, line, name: name.to_string(), why, maybe: Vec::new() });
        }
    }

    // ---------- statements ----------

    /// Reads statements in order. True when the code after them is not reached.
    fn block(&mut self, body: &'a [Stmt], env: &mut Env<'a>) -> bool {
        for (at, stmt) in body.iter().enumerate() {
            // Spring: the setting that `@Value` names is read by the field below it.
            let from = env.from;
            if let Some(field) = self.annotated_field(body, at, env) {
                env.from = field;
            }
            let stop = self.statement(stmt, env);
            env.from = from;
            if stop {
                self.late_functions(&body[at + 1..], env);
                return true;
            }
        }
        false
    }

    /// JavaScript and TypeScript: a function written after the `return`, as a handler at the end of a
    /// component, still runs, as the language lifts it to the top of its block.
    fn late_functions(&mut self, rest: &'a [Stmt], env: &mut Env<'a>) {
        if self.n.world.files[env.file].lang != Lang::TypeScript {
            return;
        }
        for stmt in rest {
            if let Stmt::Function(f) = stmt {
                self.define_function(f, env);
            }
        }
    }

    /// Reads each branch from the same starting point and joins what they leave behind.
    fn branches(&mut self, bodies: Vec<(&'a [Stmt], Option<(String, Val)>)>, env: &mut Env<'a>) -> bool {
        let Some(start) = env.layers.last().cloned() else {
            for (body, _) in bodies {
                self.block(body, env);
            }
            return false;
        };
        let mut left: Vec<Layer> = Vec::new();
        // C#, Java, PHP and Go: what a check says about a variable holds inside its branch only.
        let checked = self.checked(env.file);
        for (body, known) in bodies {
            let mut layer = start.clone();
            let narrowed = known.as_ref().map(|(name, _)| name.clone());
            if let Some((name, val)) = known {
                layer.slots.insert(name, Slot::Value(val));
            }
            *env.layers.last_mut().expect("checked above") = layer;
            if !self.block(body, env) {
                let mut after = env.layers.last().expect("checked above").clone();
                if let Some(name) = narrowed.filter(|_| checked) {
                    match start.slots.get(&name) {
                        Some(before) => after.slots.insert(name, before.clone()),
                        None => after.slots.remove(&name),
                    };
                }
                left.push(after);
            }
        }
        let all_end = left.is_empty();
        let joined = join_layers(left).unwrap_or(start);
        *env.layers.last_mut().expect("checked above") = joined;
        all_end
    }

    fn statement(&mut self, stmt: &'a Stmt, env: &mut Env<'a>) -> bool {
        match stmt {
            Stmt::Import { dotted, known_as, line } => {
                let place = self.n.module(env.file, 0, dotted);
                // Rust: `crate`, `super` and the modules written inside the file are no imports.
                if *line > 0 || self.n.world.files[env.file].lang != Lang::Rust {
                    self.import(env, place.clone(), dotted, *line);
                }
                if !env.layers.is_empty() {
                    let name = known_as.as_deref().unwrap_or(dotted.split('.').next().unwrap_or(dotted));
                    let place = match known_as {
                        Some(_) => place,
                        None => self.n.module(env.file, 0, name),
                    };
                    self.bind_import(env, name, place, *line);
                }
            }
            Stmt::From { dotted, up, names, all, line } => {
                if *all {
                    let place = self.n.module(env.file, *up, dotted);
                    self.import(env, place, dotted, *line);
                }
                // `export { a as b }` gives a name of this file another name. That is no import.
                let own = dotted.is_empty() && *up == 0;
                for one in names {
                    let place = self.n.from_import(env.file, *up, dotted, &one.name);
                    if !own {
                        self.import(env, place.clone(), &one.name, one.line);
                    }
                    if !env.layers.is_empty() {
                        self.bind_import(env, &one.known_as, place, one.line);
                    }
                }
            }
            Stmt::Assign { targets, hint, value } => self.assign(targets, hint.as_ref(), value.as_ref(), env),
            Stmt::Change(target, value) => {
                self.expr(value, Role::Use, env);
                self.expr(target, Role::Use, env);
                if let ExprKind::Index(base, _) = &target.kind {
                    let held = self.quiet(base, Role::Base, env);
                    self.item(&held, "__setitem__", base.line, env);
                }
            }
            Stmt::Delete(targets) => {
                for target in targets {
                    match &target.kind {
                        ExprKind::Index(base, keys) => {
                            let held = self.expr(base, Role::Base, env);
                            for k in keys {
                                self.expr(k, Role::Use, env);
                            }
                            self.item(&held, "__delitem__", base.line, env);
                        }
                        _ => {
                            self.expr(target, Role::Use, env);
                        }
                    }
                }
            }
            Stmt::Expr(e) => {
                self.expr(e, Role::Use, env);
            }
            Stmt::Return(value, _) => {
                if let Some(e) = value {
                    let val = self.expr(e, Role::Use, env);
                    merge(&mut env.given, val);
                }
                return true;
            }
            Stmt::Raise(parts) => {
                for e in parts {
                    self.expr(e, Role::Use, env);
                }
                return true;
            }
            Stmt::Jump => return true,
            Stmt::Global(_) => {}
            Stmt::If { test, body, other } => {
                self.expr(test, Role::Use, env);
                let known = self.narrowed(test, env);
                return self.branches(vec![(body, known), (other, None)], env);
            }
            Stmt::While { test, body, other } => {
                self.expr(test, Role::Use, env);
                self.branches(vec![(body, None), (&[], None)], env);
                self.block(other, env);
            }
            Stmt::For { target, over, body, other } => {
                let val = self.expr(over, Role::Use, env);
                let val = match self.n.world.files[env.file].lang {
                    Lang::Rust => self.iterable(val),
                    _ => val,
                };
                self.forget_declared(target, env);
                self.set(target, items(&val), env);
                self.branches(vec![(body, None), (&[], None)], env);
                self.block(other, env);
            }
            Stmt::With { items, body } => {
                for (e, target) in items {
                    let val = self.expr(e, Role::Use, env);
                    let val = self.enter(val, e.line, env);
                    if let Some(target) = target {
                        self.set(target, val, env);
                    }
                }
                return self.block(body, env);
            }
            Stmt::Try { body, catches, other, last } => {
                let before = env.layers.last().cloned();
                let ended = self.block(body, env) || self.block(other, env);
                let after = env.layers.last().cloned();
                // An error can come at any point, so a catch can see both states.
                let start = join_layers(before.into_iter().chain(after.clone()));
                let mut all: Vec<Layer> = start.iter().cloned().collect();
                let mut left: Vec<Layer> = if ended { Vec::new() } else { after.into_iter().collect() };
                for catch in catches {
                    if let (Some(layer), Some(start)) = (env.layers.last_mut(), &start) {
                        *layer = start.clone();
                    }
                    if let Some(error) = &catch.error {
                        let val = self.expr(error, Role::Use, env);
                        let val = if matches!(error.kind, ExprKind::Tuple(_)) { items(&val) } else { val };
                        if let (Some(name), Some(layer)) = (&catch.known_as, env.layers.last_mut()) {
                            layer.slots.insert(name.clone(), Slot::Value(objects(val)));
                        }
                    }
                    let ended = self.block(&catch.body, env);
                    all.extend(env.layers.last().cloned());
                    if !ended {
                        left.extend(env.layers.last().cloned());
                    }
                }
                if let (Some(layer), Some(all)) = (env.layers.last_mut(), join_layers(all)) {
                    *layer = all;
                }
                let last_ends = self.block(last, env);
                let all_end = left.is_empty();
                // Names set in `finally` stay, so it starts from everything that can reach it.
                if last.is_empty()
                    && let (Some(layer), Some(left)) = (env.layers.last_mut(), join_layers(left))
                {
                    *layer = left;
                }
                // Outside a function nothing is followed, so the rest is always read.
                return !env.layers.is_empty() && (all_end || last_ends);
            }
            Stmt::Match { subject, cases } => {
                self.expr(subject, Role::Use, env);
                for (patterns, _) in cases {
                    for p in patterns {
                        self.expr(p, Role::Use, env);
                    }
                }
                let mut bodies: Vec<(&'a [Stmt], Option<(String, Val)>)> =
                    cases.iter().map(|(_, body)| (&body[..], None)).collect();
                bodies.push((&[], None));
                self.branches(bodies, env);
            }
            Stmt::Function(f) => self.define_function(f, env),
            Stmt::Class(c) => self.define_class(c, env),
        }
        false
    }

    fn import(&mut self, env: &Env<'a>, place: Where, name: &str, line: Line) {
        match place {
            Where::Found(found) => {
                for f in found {
                    let to = match f.target {
                        Target::Symbol(s) => s,
                        Target::File(file) => self.n.modules[file],
                        _ => continue,
                    };
                    self.emit(env, to, LinkKind::Import, line, f.likely, &f.steps);
                }
            }
            Where::Missing(why) => self.unclear(env, line, name, format!("import: {why}")),
        }
    }

    /// What a `require` written inside an expression imports: the file, or in Lua what the file
    /// returns, its name `default`, as `local x = require("a")` imports it. A Lua file that returns no
    /// name of its own is imported whole.
    fn required(&self, file: FileId, place: &Where) -> Where {
        let Where::Found(found) = place else { return place.clone() };
        if self.n.world.files[file].lang.spec().modules != crate::lang::Modules::Lua {
            return place.clone();
        }
        let mut out = Vec::new();
        for f in found {
            if let Target::File(target) = f.target {
                let mut given = self.n.lookup_exported(target, "default");
                given.retain(|g| g.target != Target::File(target));
                if !given.is_empty() {
                    out.extend(given);
                    continue;
                }
            }
            out.push(f.clone());
        }
        Where::Found(out)
    }

    fn bind_import(&mut self, env: &mut Env<'a>, name: &str, place: Where, line: Line) {
        let Where::Found(mut found) = place else { return };
        for f in &mut found {
            f.steps.insert(0, Step { file: env.file, line, what: "imported here" });
        }
        if let Some(layer) = env.layers.last_mut() {
            layer.slots.insert(name.to_string(), Slot::Bound(found.clone()));
            env.ever.insert(name.to_string(), Slot::Bound(found));
        }
    }

    fn assign(&mut self, targets: &'a [Expr], hint: Option<&'a Expr>, value: Option<&'a Expr>, env: &mut Env<'a>) {
        // Go: `x := value` declares `x` anew, with the type of the value.
        let declares = matches!(hint, Some(Expr { kind: ExprKind::Name(n), .. }) if n == crate::lang::golang::DECLARES);
        let hint = hint.filter(|_| !declares);
        if declares {
            targets.iter().for_each(|t| self.forget_declared(t, env));
        }
        let from = env.from;
        // `name = value` at the top of a file: the links belong to that name.
        if let ([one], true, None) = (targets, env.layers.is_empty(), env.class_body)
            && let ExprKind::Name(name) = &one.kind
            && let Some(Target::Symbol(s)) = self.n.lookup(env.file, name).first().map(|f| f.target.clone())
            && self.n.symbols[s].file == env.file
        {
            env.from = s;
        }
        // C# and Java: `Consumer<Beacon> each = b -> ...` gives `b` its type.
        if let (Some(hint), Some(Expr { kind: ExprKind::Func(_), .. })) = (hint, value)
            && self.checked(env.file)
        {
            env.lambda = self.delegate_params(hint, env);
        }
        let mut val = value.map(|v| self.expr(v, Role::Use, env)).unwrap_or_default();
        env.lambda.clear();
        if let Some(hint) = hint {
            let is_relation = |a: &Alt| matches!(&a.ty, Ty::Result(n) | Ty::Outside(n) if RELATIONS.contains(&n.as_str()));
            env.relation = env.class_body.is_some() && val.iter().any(is_relation);
            self.type_use(hint, env);
            env.relation = false;
            let hinted = because(self.hint(hint, env), self.step(env, hint.line, "type hint"), !self.checked(env.file));
            if self.n.world.files[env.file].lang != Lang::Python
                && let [Expr { kind: ExprKind::Name(name), .. }] = targets
                && let Some(layer) = env.layers.iter_mut().rev().find(|l| l.locals.contains(name))
            {
                layer.declared.insert(name.clone(), hinted.clone());
            }
            val = better(hinted, val);
        }
        env.from = from;
        for target in targets {
            let val = because(val.clone(), self.step(env, target.line, "assigned here"), false);
            self.set(target, val, env);
        }
    }

    /// Go: a variable that the code declares again, in a loop or with `:=`, may get another type.
    fn forget_declared(&self, target: &Expr, env: &mut Env<'a>) {
        if self.n.world.files[env.file].lang != Lang::Go {
            return;
        }
        for (name, _) in crate::names::target_names(target) {
            if let Some(layer) = env.layers.iter_mut().rev().find(|l| l.locals.contains(name)) {
                layer.declared.remove(name);
            }
        }
    }

    fn step(&self, env: &Env<'a>, line: Line, what: &'static str) -> Step {
        Step { file: env.file, line, what }
    }

    /// Gives a value to the target of an assignment or a loop.
    fn set(&mut self, target: &'a Expr, val: Val, env: &mut Env<'a>) {
        match &target.kind {
            ExprKind::Name(name) => {
                // Go: a variable keeps the type of the value it was declared with.
                let go = self.n.world.files[env.file].lang == Lang::Go;
                let layer = env.layers.iter_mut().rev().find(|l| l.locals.contains(name));
                if let Some(layer) = layer {
                    let val = match layer.declared.get(name) {
                        Some(declared) => better(declared.clone(), val),
                        None if go && informative(&val) => {
                            layer.declared.insert(name.clone(), val.clone());
                            val
                        }
                        None => val,
                    };
                    layer.slots.insert(name.clone(), Slot::Value(val.clone()));
                    match env.ever.entry(name.clone()).or_insert_with(|| Slot::Value(Vec::new())) {
                        Slot::Value(old) => merge(old, val),
                        other => *other = Slot::Value(val),
                    }
                } else if !env.layers.is_empty() {
                    // Go: `_` names nothing.
                    if go && name == "_" {
                        return;
                    }
                    // A global name, or in C#, Java and Go a field or a name around the function
                    self.expr(target, Role::Use, env);
                    if self.declares(env.file)
                        && env.class_body.is_none()
                        && let Some(layer) = env.layers.last_mut()
                    {
                        layer.narrowed.insert(name.clone(), val);
                    }
                }
            }
            ExprKind::Tuple(targets) | ExprKind::List(targets) => {
                for (i, t) in targets.iter().enumerate() {
                    self.set(t, at(&val, Some(i), false), env);
                }
            }
            // `const { repo, save: keep } = this`
            ExprKind::Dict(pairs) => {
                for (key, inner) in pairs {
                    let got = match key.as_ref().map(|k| &k.kind) {
                        Some(ExprKind::Text(name)) => {
                            self.attr(val.clone(), name, key.as_ref().map_or(target.line, |k| k.line), Role::Use, env)
                        }
                        _ => Vec::new(),
                    };
                    self.set(inner, got, env);
                }
            }
            ExprKind::Attr(base, name) => {
                // Java and Kotlin keep fields apart from methods: `this.size = n` beside `size()`
                let apart = self.n.world.files[env.file].lang.spec().fields_apart;
                // C++: `PowerDrum() : Drum(1)` makes the part of the object that its parent class
                // is, as a class's own name is in its scope. It sets no field.
                let this = matches!(&base.kind, ExprKind::Name(n) if n == "this") && self.n.world.files[env.file].lang == Lang::Cpp;
                let mut parent = false;
                for alt in self.expr(base, Role::Base, env) {
                    if let Ty::Object(class) | Ty::Class(class) = alt.ty
                        && this
                        && self.field(class, name).is_none()
                        && let Some(p) = self.order(class).classes.iter().copied().find(|c| self.n.symbols[*c].name() == name)
                    {
                        self.made(p, &alt, target.line, env);
                        parent = true;
                    } else if let Ty::Object(class) | Ty::Class(class) = alt.ty
                        && (self.find_member(class, name).is_none() || apart && self.field(class, name).is_some())
                    {
                        self.use_field(class, name, &alt, target.line, env);
                    }
                }
                if let ExprKind::Name(n) = &base.kind
                    && Some(n.as_str()) == env.self_name
                    && !parent
                {
                    merge(env.attrs.entry(name.clone()).or_default(), val);
                }
            }
            ExprKind::Index(base, keys) => {
                let held = self.expr(base, Role::Base, env);
                let mut key = Vec::new();
                for k in keys {
                    key = self.expr(k, Role::Use, env);
                }
                self.item(&held, "__setitem__", base.line, env);
                self.add_to(base, key, val, env);
            }
            _ => {
                self.expr(target, Role::Use, env);
            }
        }
    }

    /// `x[key]`, `x[key] = item` and `del x[key]` each run a method of `x`. Gives what it returns.
    fn item(&mut self, held: &Val, method: &str, line: Line, env: &Env<'a>) -> Val {
        let mut out = Vec::new();
        for alt in held {
            let Ty::Object(class) = alt.ty else { continue };
            if let Some(m) = self.find_member(class, method) {
                self.emit(env, m, LinkKind::Call, line, alt.likely, &alt.why);
                merge(&mut out, self.returned(m, Some(class)));
            }
        }
        out
    }

    /// `list.append(item)` and `dict[key] = item` say what a local list or dict holds.
    fn add_to(&mut self, container: &Expr, key: Val, item: Val, env: &mut Env<'a>) {
        let ExprKind::Name(name) = &container.kind else { return };
        let layer = env.layers.iter_mut().rev().find(|l| l.slots.contains_key(name));
        if let Some(Slot::Value(val)) = layer.and_then(|l| l.slots.get_mut(name))
            && depth(&item) < 4
        {
            for alt in val {
                match &mut alt.ty {
                    Ty::Each(inner) => merge(inner, item.clone()),
                    Ty::Dict(k, v) => {
                        merge(k, key.clone());
                        merge(v, item.clone());
                    }
                    _ => {}
                }
            }
        }
    }

    /// `if isinstance(x, Ship):` says what `x` is inside.
    fn narrowed(&mut self, test: &'a Expr, env: &mut Env<'a>) -> Option<(String, Val)> {
        // C#, Java and PHP: `x instanceof Ship && ...` holds where both hold.
        if let ExprKind::Binary(op, left, right) = &test.kind
            && op == "and"
            && self.checked(env.file)
        {
            return self.narrowed(left, env).or_else(|| self.narrowed(right, env));
        }
        let ExprKind::Call(f, args) = &test.kind else { return None };
        let (ExprKind::Name(f), [x, class]) = (&f.kind, &args[..]) else { return None };
        let ExprKind::Name(x) = &x.value.kind else { return None };
        if f != "isinstance" {
            return None;
        }
        let val = self.quiet(&class.value, Role::Base, env);
        let val = if matches!(class.value.kind, ExprKind::Tuple(_)) { items(&val) } else { val };
        let val = because(objects(val), self.step(env, test.line, "checked here"), false);
        (!val.is_empty()).then(|| (x.clone(), val))
    }

    /// What `with value as x` gives to `x`.
    fn enter(&mut self, val: Val, line: Line, env: &mut Env<'a>) -> Val {
        let mut out = Vec::new();
        for alt in val {
            match &alt.ty {
                Ty::Object(class) => {
                    let mut given = Vec::new();
                    for name in ["__enter__", "__aenter__", "__exit__", "__aexit__"] {
                        if let Some(m) = self.find_member(*class, name) {
                            self.emit(env, m, LinkKind::Call, line, alt.likely, &alt.why);
                            if name.ends_with("enter__") {
                                merge(&mut given, self.returned(m, Some(*class)));
                            }
                        }
                    }
                    merge(&mut out, if given.is_empty() { vec![alt] } else { given });
                }
                Ty::Each(_) => merge(&mut out, items(&vec![alt])),
                _ => merge(&mut out, vec![alt]),
            }
        }
        out
    }

    // ---------- definitions ----------

    fn define_function(&mut self, f: &'a Function, env: &mut Env<'a>) {
        let Some(id) = self.n.symbol_of(f) else { return };
        let from = std::mem::replace(&mut env.from, id);
        for e in &f.decorators {
            self.expr(e, Role::Use, env);
            self.named_fixtures(e, env);
            self.route(e, id, env);
            self.hears(e, id, env);
        }
        for p in &f.params {
            if let Some(hint) = &p.hint {
                self.type_use(hint, env);
            }
            // Ruby works out a default value inside the method, where `self` is the object.
            if let Some(default) = &p.default
                && self.n.world.files[env.file].lang != Lang::Ruby
            {
                self.expr(default, Role::Use, env);
            }
            if let Some(fixture) = self.fixture(f, p, env.file, env.class_body) {
                self.emit(env, fixture, LinkKind::Ref, p.line, false, &[]);
            }
        }
        if let Some(e) = &f.returns {
            self.type_use(e, env);
        }
        if let Some(class) = env.class_body {
            self.overrides(class, id, f, env);
        }
        env.from = from;
        if env.layers.is_empty() || env.class_body.is_some() {
            let mut inner = self.env(env.file, id);
            inner.emit = env.emit;
            inner.follows_web = env.follows_web;
            inner.class = env.class_body;
            inner.object = env.class_body;
            inner.layers = env.layers.clone();
            self.function_body(f, &mut inner);
        } else {
            self.bind_definition(env, &f.name, id);
            env.waiting.push((id, f));
        }
    }

    /// Whether the compiler holds the code to its types, as in C# and Java: then a type that the
    /// code writes is sure.
    fn checked(&self, file: FileId) -> bool {
        self.n.world.files[file].lang.spec().spaces
    }

    fn bind_definition(&mut self, env: &mut Env<'a>, name: &str, id: SymId) {
        let found = vec![Found { target: Target::Symbol(id), likely: false, steps: Vec::new() }];
        if let Some(layer) = env.layers.last_mut() {
            layer.slots.insert(name.to_string(), Slot::Bound(found.clone()));
            env.ever.insert(name.to_string(), Slot::Bound(found));
        }
    }

    fn overrides(&mut self, class: SymId, id: SymId, f: &Function, env: &Env<'a>) {
        // A constructor is called on its own class, never through the parent.
        if matches!(f.name.as_str(), "__init__" | "__new__" | "__post_init__" | "__init_subclass__" | "constructor") {
            return;
        }
        // C++: a member function that its class only declares overrides from where it is written.
        if self.n.c_home(id).is_some_and(|home| home != id) {
            return;
        }
        // Ruby: a method of the class itself is one of a parent class, never of a module it includes.
        if let Some(name) = f.name.strip_prefix(crate::lang::ruby::OWN)
            && self.n.world.files[env.file].lang == Lang::Ruby
        {
            let above = self.superclass(class).and_then(|p| self.ruby_class_method(p, name));
            if let Some((m, _)) = above.filter(|(m, _)| *m != id) {
                self.emit(env, m, LinkKind::Overrides, f.line, false, &[]);
            }
            return;
        }
        let parents = self.order(class);
        // The other parts of a class are the class: a method there is no parent's.
        let group: Vec<SymId> = std::iter::once(class).chain(self.n.parts_of(class).iter().copied()).collect();
        let above = parents
            .classes
            .iter()
            .skip(1)
            .filter(|c| !group.contains(c))
            .find_map(|c| self.n.member(*c, &f.name))
            .filter(|m| !self.n.symbols[*m].parent.is_some_and(|p| group.contains(&p)));
        // C# and Java: a method that takes other parameters is an overload, and overrides nothing.
        let count = f.params.iter().filter(|p| p.name != "this").count();
        let same = |m: SymId| {
            !self.n.world.files[env.file].lang.spec().spaces
                || self.n.symbols[m].defs.iter().any(|d| !matches!(d, Def::Function(g) if !takes(g, count)))
        };
        if let Some(above) = above
            && above != id
            && self.n.symbols[above].kind == Kind::Method
            && same(above)
        {
            self.emit(env, above, LinkKind::Overrides, f.line, false, &[]);
        }
    }

    fn define_class(&mut self, c: &'a Class, env: &mut Env<'a>) {
        let Some(id) = self.n.symbol_of(c) else { return };
        let mut inner = env.clone();
        inner.from = id;
        inner.waiting.clear();
        for e in &c.decorators {
            self.expr(e, Role::Use, &mut inner);
            self.named_fixtures(e, &mut inner);
        }
        for base in &c.bases {
            if base.name.is_some() {
                self.expr(&base.value, Role::Use, &mut inner);
                continue;
            }
            let (parent, keys) = match &base.value.kind {
                ExprKind::Index(parent, keys) => (&**parent, &keys[..]),
                _ => (&base.value, &[][..]),
            };
            for alt in self.expr(parent, Role::Base, &mut inner) {
                if let Ty::Class(p) = alt.ty {
                    self.emit(&inner, p, LinkKind::Inherits, parent.line, alt.likely, &alt.why);
                }
            }
            for k in keys {
                self.expr(k, Role::Use, &mut inner);
            }
        }
        if !env.layers.is_empty() {
            self.bind_definition(env, &c.name, id);
            self.bind_definition(&mut inner, &c.name, id);
        }
        inner.class = Some(id);
        inner.object = Some(id);
        inner.class_body = Some(id);
        self.block(&c.body, &mut inner);
    }

    /// Reads the body of a function. `env` has its class and the layers around it.
    fn function_body(&mut self, f: &'a Function, env: &mut Env<'a>) {
        let mut layer = Layer { locals: Rc::new(locals(f, self.declares(env.file))), ..Layer::default() };
        // C#: the first parameter of an extension method, `this Ship ship`, is no object of the class.
        let is_static = has_decorator(f, "staticmethod") || has_decorator(f, "extension");
        // Kotlin and Dart: the code of an extension names the members of its object without `this`.
        layer.receiver = has_decorator(f, "extension") && matches!(self.n.world.files[env.file].lang, Lang::Kotlin | Lang::Dart);
        for (i, p) in f.params.iter().enumerate() {
            if i == 0
                && !is_static
                && !p.spread
                && let (Some(_), Some(object)) = (env.class, env.object)
                && self.n.symbols[env.from].kind == Kind::Method
            {
                env.self_name = Some(&p.name);
                let of_class = has_decorator(f, "classmethod")
                    || matches!(f.name.as_str(), "__new__" | "__init_subclass__" | "__class_getitem__");
                let ty = if of_class { Ty::Class(object) } else { Ty::Object(object) };
                layer.slots.insert(p.name.clone(), Slot::Value(one(ty)));
                continue;
            }
            let val = self.param(f, p, env);
            let val = self.given_by_caller(f, p, val, env);
            layer.slots.insert(p.name.clone(), Slot::Value(val));
        }
        env.class_body = None;
        env.ruby_block = None;
        env.loading = false;
        env.ever = layer.slots.clone();
        env.layers.push(layer);
        if self.n.world.files[env.file].lang == Lang::Ruby {
            for default in f.params.iter().filter_map(|p| p.default.as_ref()) {
                self.expr(default, Role::Use, env);
            }
        }
        self.hoist(&f.body, env);
        self.block(&f.body, env);
        if let Some(layer) = env.layers.last_mut() {
            layer.slots = std::mem::take(&mut env.ever);
        }
        for (id, inner) in std::mem::take(&mut env.waiting) {
            let mut inside = env.clone();
            inside.from = id;
            inside.sends.clear();
            self.function_body(inner, &mut inside);
            env.sends.extend(inside.sends);
            for (name, val) in inside.attrs.take() {
                merge(env.attrs.entry(name).or_default(), val);
            }
        }
        env.layers.pop();
    }

    fn param(&mut self, f: &'a Function, p: &'a Param, env: &mut Env<'a>) -> Val {
        let mut val = Vec::new();
        if let Some(hint) = &p.hint {
            let step = self.step(env, hint.line, "type hint");
            val = because(self.hint(hint, env), step, !self.checked(env.file));
        }
        if (!informative(&val) || is_vague(&val))
            && let Some(default) = &p.default
        {
            let given = self.quiet(default, Role::Use, env);
            val = better(val, because(given, self.step(env, default.line, "default value"), true));
        }
        if !informative(&val) || is_vague(&val) {
            if let Some(now) = self.asking.last_mut() {
                now.params.insert((env.from, p.name.as_str()));
            }
            if let Some(passed) = self.passed.get(&(env.from, p.name.clone())) {
                val = better(val, passed.clone());
            }
        }
        if (val.is_empty() || is_vague(&val))
            && let Some(fixture) = self.fixture(f, p, env.file, env.class)
        {
            let given = self.unwrapped(fixture);
            val = better(val, because(given, self.step(env, p.line, "test fixture"), true));
        }
        match p.spread {
            true => each(val),
            false => val,
        }
    }

    // ---------- test fixtures ----------

    /// pytest gives a test the fixture that has the name of its parameter.
    fn fixture(&self, f: &Function, p: &Param, file: FileId, class: Option<SymId>) -> Option<SymId> {
        let takes = f.name.starts_with("test") || fixture_name(f).is_some();
        if !takes || p.default.is_some() || p.spread || !self.n.world.files[file].is_test {
            return None;
        }
        self.find_fixture(&p.name, file, class).filter(|s| self.n.symbol_of(f) != Some(*s))
    }

    fn find_fixture(&self, name: &str, file: FileId, class: Option<SymId>) -> Option<SymId> {
        let is_fixture = |s: SymId| {
            self.n.symbols[s].defs.iter().any(|d| matches!(d, Def::Function(f) if fixture_name(f) == Some(name)))
        };
        if let Some(s) = class.and_then(|c| self.n.member(c, name)).filter(|s| is_fixture(*s)) {
            return Some(s);
        }
        let here = &self.n.world.files[file];
        let mut places = vec![file];
        let mut dir = Some(here.dir());
        while let Some(d) = dir {
            let path = crate::world::join(d, "conftest.py");
            places.extend(self.n.file_at(here.repo, &path));
            dir = if d.is_empty() { None } else { Some(d.rsplit_once('/').map_or("", |(up, _)| up)) };
        }
        places.into_iter().find_map(|place| {
            let direct = self.n.lookup(place, name).into_iter().find_map(|f| match f.target {
                Target::Symbol(s) if is_fixture(s) => Some(s),
                _ => None,
            });
            direct.or_else(|| self.n.functions_in(place).filter(|s| is_fixture(*s)).min())
        })
    }

    /// `@pytest.mark.usefixtures("name")`
    fn named_fixtures(&mut self, decorator: &Expr, env: &mut Env<'a>) {
        let ExprKind::Call(f, args) = &decorator.kind else { return };
        if last_name(f) != Some("usefixtures") {
            return;
        }
        for arg in args {
            if let ExprKind::Text(name) = &arg.value.kind
                && let Some(fixture) = self.find_fixture(name, env.file, env.class_body)
            {
                self.emit(env, fixture, LinkKind::Ref, arg.value.line, false, &[]);
            }
        }
    }

    // ---------- classes ----------

    /// The class and its parents, in the order Python looks for a method.
    fn order(&mut self, class: SymId) -> Rc<Order> {
        let memo = Memo::Order(class);
        if self.orders.contains_key(&class) {
            self.uses(memo);
            return self.order_inner(class);
        }
        self.begin();
        let found = self.order_inner(class);
        self.end(memo);
        found
    }

    fn order_inner(&mut self, class: SymId) -> Rc<Order> {
        if let Some(known) = self.orders.get(&class) {
            return known.clone();
        }
        // While it is being worked out, a class that inherits from itself ends here.
        self.orders.insert(class, Rc::new(Order { classes: vec![class], outside: true, outside_parents: Vec::new(), choices: Vec::new() }));
        let (mut parents, mut outside, mut choices) = (Vec::new(), false, Vec::new());
        let mut outside_parents: Vec<String> = Vec::new();
        let n = self.n;
        let parts = n.parts_of(class);
        let defs = std::iter::once(class).chain(parts.iter().copied()).flat_map(|p| n.symbols[p].defs.iter().map(move |d| (p, d)));
        for (part, def) in defs {
            let Def::Class(c) = def else { continue };
            let mut env = self.env(n.symbols[part].file, part);
            // C# and Java: the parent of a class inside another may be a class of the one around.
            if n.world.files[n.symbols[part].file].lang.spec().spaces {
                env.class = n.symbols[part].parent.filter(|p| n.symbols[*p].kind == Kind::Class);
            }
            // Ruby: a parent is a constant of the classes around, as the code of the class sees it.
            if n.world.files[n.symbols[part].file].lang == Lang::Ruby {
                env.class = Some(part);
            }
            for base in c.bases.iter().filter(|b| b.name.is_none()) {
                let parent = match &base.value.kind {
                    ExprKind::Index(parent, _) => parent,
                    _ => &base.value,
                };
                let found = self.ruby_place(parent, &env, part);
                outside |= found.is_empty();
                let classes = |f: &Found| matches!(f.target, Target::Symbol(s) if n.symbols[s].kind == Kind::Class);
                if found.iter().filter(|f| classes(f)).count() > 1 && found.iter().any(|f| f.likely) {
                    choices.extend(found.iter().filter_map(|f| match f.target {
                        Target::Symbol(s) if classes(f) && s != class => Some(s),
                        _ => None,
                    }));
                }
                for f in found {
                    match f.target {
                        Target::Symbol(s) if n.symbols[s].kind == Kind::Class => {
                            if s != class && !parts.contains(&s) && !parents.contains(&s) {
                                parents.push(s);
                            }
                        }
                        Target::Outside(name) => {
                            let last = name.rsplit('.').next().unwrap_or("");
                            outside |= !PLAIN_PARENTS.contains(&last);
                            if !outside_parents.contains(&name) {
                                outside_parents.push(name);
                            }
                        }
                        // A name that stands for a class, as `typedef Drum Spool`: the parent is that class.
                        Target::Symbol(_) => {
                            let named: Vec<SymId> = self
                                .quiet(parent, Role::Base, &mut env)
                                .into_iter()
                                .filter_map(|alt| match alt.ty {
                                    Ty::Class(c) => Some(c),
                                    _ => None,
                                })
                                .collect();
                            outside |= named.is_empty();
                            for s in named {
                                if s != class && !parts.contains(&s) && !parents.contains(&s) {
                                    parents.push(s);
                                }
                            }
                        }
                        _ => outside = true,
                    }
                }
            }
        }
        let mut lists: Vec<Vec<SymId>> = Vec::new();
        for p in &parents {
            let above = self.order(*p);
            outside |= above.outside;
            for name in &above.outside_parents {
                if !outside_parents.contains(name) {
                    outside_parents.push(name.clone());
                }
            }
            choices.extend(above.choices.iter().filter(|c| !choices.contains(c)).copied().collect::<Vec<_>>());
            lists.push(above.classes.clone());
        }
        lists.push(parents);
        let mut classes = vec![class];
        classes.extend(parts);
        loop {
            lists.retain(|l| !l.is_empty());
            let Some(first) = lists.first().map(|l| l[0]) else { break };
            let next = lists
                .iter()
                .map(|l| l[0])
                .find(|c| !lists.iter().any(|l| l[1..].contains(c)))
                .unwrap_or(first);
            if !classes.contains(&next) {
                classes.push(next);
            }
            for l in &mut lists {
                l.retain(|c| *c != next);
            }
        }
        let order = Rc::new(Order { classes, outside, outside_parents, choices });
        self.orders.insert(class, order.clone());
        order
    }

    /// The same method in the other parents the code may mean, when `first` was found in one of
    /// them or above it. Empty when the class itself, or a parent before the choice, has it.
    fn other_members(&mut self, class: SymId, name: &str, first: SymId) -> Vec<SymId> {
        let order = self.order(class);
        if order.choices.is_empty() {
            return Vec::new();
        }
        let at = |c: &SymId| order.classes.iter().position(|x| x == c);
        let found_at = order.classes.iter().position(|c| self.n.member(*c, name) == Some(first));
        let choice_at = order.choices.iter().filter_map(at).min();
        if found_at.is_none_or(|f| choice_at.is_none_or(|c| f < c)) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for parent in order.choices.clone() {
            if let Some(m) = self.find_member(parent, name)
                && m != first
                && !out.contains(&m)
            {
                out.push(m);
            }
        }
        out
    }

    /// PowerBuilder: a control inside a control, as a tab page of a tab, is a class of the same
    /// object, and a descendant of the object may write it again: `tab_1.tabpage_1` is the one of
    /// the object around.
    fn inner_control(&mut self, class: SymId, name: &str) -> Option<SymId> {
        let n = self.n;
        if n.world.files[n.symbols[class].file].lang != Lang::PowerBuilder {
            return None;
        }
        let object = n.symbols[class].parent.filter(|p| n.symbols[*p].kind == Kind::Class)?;
        self.find_member(object, name).filter(|m| n.symbols[*m].kind == Kind::Class && *m != class)
    }

    /// `use_member` for each method the code may mean
    fn use_members(&mut self, first: SymId, class: SymId, alt: &Alt, role: Role, line: Line, env: &mut Env<'a>) -> Val {
        let name = self.n.symbols[first].name().to_string();
        let others = self.other_members(class, &name, first);
        if others.is_empty() {
            return self.use_member(first, class, alt, role, line, env);
        }
        let mut either = alt.clone();
        either.likely = true;
        let mut out = self.use_member(first, class, &either, role, line, env);
        for m in others {
            merge(&mut out, self.use_member(m, class, &either, role, line, env));
        }
        out
    }

    /// `__init__` in Python, `constructor` in TypeScript
    /// Links the making of an object of the class, and gives its constructor. C++: a constructor
    /// written in another file than its class is what the code calls there, and the class is
    /// only named.
    fn made(&mut self, class: SymId, alt: &Alt, line: Line, env: &Env<'a>) -> Option<SymId> {
        let init = self.constructor(class);
        let cpp = self.n.world.files[self.n.symbols[class].file].lang == Lang::Cpp;
        let own = init.and_then(|i| self.n.c_home(i)).filter(|_| cpp);
        let apart = own.is_some_and(|h| self.n.symbols[h].file != self.n.symbols[class].file);
        self.emit(env, class, if apart { LinkKind::Ref } else { LinkKind::Call }, line, alt.likely, &alt.why);
        if let Some(init) = init {
            self.emit(env, init, LinkKind::Call, line, alt.likely, &alt.why);
        }
        init
    }

    fn constructor(&mut self, class: SymId) -> Option<SymId> {
        if self.n.world.files[self.n.symbols[class].file].lang == Lang::Ruby {
            return self.find_member(class, "initialize");
        }
        self.find_member(class, "__init__").or_else(|| self.find_member(class, "constructor"))
    }

    /// Ruby: a constant, looked up in the classes around the code, nearest first, then in the
    /// parents of the nearest one, then at the top
    fn ruby_const(&mut self, env: &Env<'a>, name: &str) -> Vec<Found> {
        let n = self.n;
        let file = env.file;
        let found = |s: SymId| match n.ruby_seen(s, file) {
            Some(s) => vec![Found { target: Target::Symbol(s), likely: false, steps: Vec::new() }],
            None => Vec::new(),
        };
        if let Some(top) = name.strip_prefix(crate::lang::ruby::ROOT) {
            return self.ruby_top(env, top);
        }
        let is_path = |c: SymId| n.symbols[c].defs.iter().all(|d| matches!(d, Def::Class(k) if crate::lang::ruby::has_decorator(k, crate::lang::ruby::PATH)));
        let mut around = Vec::new();
        let mut at = env.class_body.or(env.class);
        while let Some(c) = at {
            if n.symbols[c].kind == Kind::Class && !is_path(c) {
                around.push(c);
            }
            at = n.symbols[c].parent;
        }
        for &c in &around {
            if let Some(m) = self.ruby_own_constant(c, name)
                && let got @ [_, ..] = &found(m)[..]
            {
                return got.to_vec();
            }
        }
        if let Some(&first) = around.first() {
            for c in self.order(first).classes.clone() {
                if let Some(m) = self.ruby_own_constant(c, name)
                    && let got @ [_, ..] = &found(m)[..]
                {
                    return got.to_vec();
                }
            }
        }
        self.ruby_top(env, name)
    }

    /// Ruby: a class or a constant that a class has itself, in any of its parts. A constant set
    /// in the code of a class is kept as a field of it.
    fn ruby_own_constant(&self, class: SymId, name: &str) -> Option<SymId> {
        let n = self.n;
        let constant = |s: &SymId| matches!(n.symbols[*s].kind, Kind::Class | Kind::Variable);
        n.member(class, name).filter(constant).or_else(|| {
            std::iter::once(class).chain(n.parts_of(class).iter().copied()).find_map(|c| n.fields.get(&c)?.get(name).copied())
        })
    }

    /// Ruby: a constant at the top. Ruby's own come after the code's.
    fn ruby_top(&self, env: &Env<'a>, name: &str) -> Vec<Found> {
        let mut all: Vec<SymId> = Vec::new();
        for s in self.n.ruby_top(name).iter().filter_map(|s| self.n.ruby_seen(*s, env.file)) {
            if !all.contains(&s) {
                all.push(s);
            }
        }
        if all.is_empty() && self.n.is_builtin(env.file, name) {
            return vec![Found { target: Target::Outside(format!("builtins.{name}")), likely: false, steps: Vec::new() }];
        }
        let likely = all.len() > 1;
        all.into_iter().map(|s| Found { target: Target::Symbol(s), likely, steps: Vec::new() }).collect()
    }

    /// Ruby: a method written outside any class, which is a method of every object
    fn ruby_object_method(&mut self, name: &str, alt: &Alt, role: Role, line: Line, env: &mut Env<'a>) -> Option<Val> {
        if crate::lang::ruby::is_constant(name) {
            return None;
        }
        let mut found = self.ruby_top(env, name);
        found.retain(|f| matches!(f.target, Target::Symbol(s) if matches!(self.n.symbols[s].kind, Kind::Function | Kind::Method)));
        if found.is_empty() {
            return None;
        }
        for f in &mut found {
            f.likely |= alt.likely;
            f.steps.splice(0..0, alt.why.iter().cloned());
        }
        Some(self.found(found, role, line, env))
    }

    /// Ruby: `Ship::Crane`, a constant of a class or of its parents; `Ship.make`, a method of
    /// the class itself or of a module it extends; and `Ship.new`, which makes a ship
    fn ruby_class_attr(&mut self, class: SymId, name: &str, alt: &Alt, role: Role, line: Line, env: &mut Env<'a>) -> Val {
        let n = self.n;
        if crate::lang::ruby::is_constant(name) && role != Role::Callee {
            let member = self.order(class).classes.clone().into_iter().find_map(|c| self.ruby_own_constant(c, name));
            return match member.and_then(|m| n.ruby_seen(m, env.file)) {
                Some(m) => {
                    let found = vec![Found { target: Target::Symbol(m), likely: alt.likely, steps: alt.why.clone() }];
                    self.found(found, role, line, env)
                }
                None => Vec::new(),
            };
        }
        if let Some((m, on)) = self.ruby_class_method(class, name) {
            return self.use_members(m, on, alt, role, line, env);
        }
        if name == "new" {
            // `Ship.new` is the class, which the call makes an object of.
            return one(Ty::Class(class));
        }
        // A block in the code of a class, as `it "sails" do ... end`, may run on an object of
        // it: a method of the objects, if there is one, is likely the one it calls.
        if env.ruby_block == Some(class)
            && let Some(m) = self.find_member(class, name)
            && n.symbols[m].kind == Kind::Method
        {
            let likely = Alt { likely: true, ..alt.clone() };
            return self.use_members(m, class, &likely, role, line, env);
        }
        if let Some(got) = self.ruby_object_method(name, alt, role, line, env) {
            return got;
        }
        outside(&format!("builtins.Class.{name}"))
    }

    /// Ruby: a method of the class itself, as `def self.make`, of a parent class, or of a module
    /// that one of them extends, with the class or module that has it. A module that a class
    /// includes gives it no such method.
    fn ruby_class_method(&mut self, class: SymId, name: &str) -> Option<(SymId, SymId)> {
        let own = format!("{}{name}", crate::lang::ruby::OWN);
        let mut seen = Vec::new();
        let mut at = Some(class);
        while let Some(c) = at.filter(|c| !seen.contains(c)) {
            seen.push(c);
            if let Some(m) = self.n.member(c, &own) {
                return Some((m, c));
            }
            for &module in self.extended(c).iter() {
                if let Some(m) = self.find_member(module, name) {
                    return Some((m, module));
                }
            }
            at = self.superclass(c);
        }
        None
    }

    /// Ruby: the parent class of a class, which is the one of its parents that is no module
    fn superclass(&mut self, class: SymId) -> Option<SymId> {
        let memo = Memo::Superclass(class);
        if self.superclasses.contains_key(&class) {
            self.uses(memo);
            return self.superclass_inner(class);
        }
        self.begin();
        let found = self.superclass_inner(class);
        self.end(memo);
        found
    }

    fn superclass_inner(&mut self, class: SymId) -> Option<SymId> {
        if let Some(known) = self.superclasses.get(&class) {
            return *known;
        }
        self.superclasses.insert(class, None);
        let n = self.n;
        let is_module = |s: SymId| {
            std::iter::once(s)
                .chain(n.parts_of(s).iter().copied())
                .any(|p| n.symbols[p].defs.iter().any(|d| matches!(d, Def::Class(c) if crate::lang::ruby::has_decorator(c, "module"))))
        };
        let mut found = None;
        'parts: for part in std::iter::once(class).chain(n.parts_of(class).iter().copied()) {
            for def in &n.symbols[part].defs {
                let Def::Class(c) = def else { continue };
                if crate::lang::ruby::has_decorator(c, "module") {
                    break 'parts;
                }
                let mut env = self.env(n.symbols[part].file, part);
                env.class = Some(part);
                for base in c.bases.iter().filter(|b| b.name.is_none()) {
                    for f in self.ruby_place(&base.value, &env, part) {
                        if let Target::Symbol(s) = f.target
                            && n.symbols[s].kind == Kind::Class
                            && !is_module(s)
                        {
                            found = Some(s);
                            break 'parts;
                        }
                    }
                }
            }
        }
        self.superclasses.insert(class, found);
        found
    }

    /// What a parent of a class names. Ruby: a parent written as `class A < B` is looked up from
    /// the code around the class, after the class itself.
    fn ruby_place(&mut self, e: &Expr, env: &Env<'a>, part: SymId) -> Vec<Found> {
        let found = self.place(e, env);
        if !found.is_empty() || self.n.world.files[env.file].lang != Lang::Ruby {
            return found;
        }
        let mut outer = env.clone();
        outer.class = self.n.symbols[part].parent.filter(|p| self.n.symbols[*p].kind == Kind::Class);
        self.place(e, &outer)
    }

    /// Ruby: the modules that a class extends, in any of its parts
    fn extended(&mut self, class: SymId) -> Rc<Vec<SymId>> {
        let memo = Memo::Extended(class);
        if self.extends.contains_key(&class) {
            self.uses(memo);
            return self.extended_inner(class);
        }
        self.begin();
        let found = self.extended_inner(class);
        self.end(memo);
        found
    }

    fn extended_inner(&mut self, class: SymId) -> Rc<Vec<SymId>> {
        if let Some(known) = self.extends.get(&class) {
            return known.clone();
        }
        self.extends.insert(class, Rc::new(Vec::new()));
        let n = self.n;
        let mut out = Vec::new();
        for part in std::iter::once(class).chain(n.parts_of(class).iter().copied()) {
            for def in &n.symbols[part].defs {
                let Def::Class(c) = def else { continue };
                let env = self.env(n.symbols[part].file, part);
                let mut env = env;
                env.class = Some(part);
                // The module extended last is looked at first.
                for base in c.bases.iter().rev().filter(|b| b.name.as_deref() == Some(crate::lang::ruby::EXTEND)) {
                    for f in self.ruby_place(&base.value, &env, part) {
                        if let Target::Symbol(s) = f.target
                            && n.symbols[s].kind == Kind::Class
                            && !out.contains(&s)
                        {
                            out.push(s);
                        }
                    }
                }
            }
        }
        let out = Rc::new(out);
        self.extends.insert(class, out.clone());
        out
    }

    fn find_member(&mut self, class: SymId, name: &str) -> Option<SymId> {
        self.order(class).classes.iter().find_map(|c| self.n.member(*c, name))
    }

    /// Whether a name used inside the class is its field: the class has no method of that name, or
    /// in Java, which keeps the two apart, the name is not called.
    fn names_field(&mut self, class: SymId, name: &str, role: Role, env: &Env<'a>) -> bool {
        match self.find_member(class, name) {
            None => true,
            Some(_) => {
                let lang = self.n.world.files[env.file].lang;
                role != Role::Callee && (lang.spec().java_types || lang.spec().fields_apart) && self.field(class, name).is_some()
            }
        }
    }

    /// Whether a function's names are the ones it declares, and not all that it sets
    fn declares(&self, file: FileId) -> bool {
        self.n.world.files[file].lang.spec().declares
    }

    /// The field of the class or of a parent with this name
    fn field(&mut self, class: SymId, name: &str) -> Option<SymId> {
        let n = self.n;
        self.order(class).classes.iter().find_map(|c| n.fields.get(c)?.get(name).copied())
    }

    /// A read or a write of a field, when the class has one of this name and no method. The place
    /// that sets it first is where it is, and no use of it.
    fn use_field(&mut self, class: SymId, name: &str, alt: &Alt, line: Line, env: &mut Env<'a>) {
        if let Some(f) = self.field(class, name)
            && (self.n.symbols[f].file, self.n.symbols[f].line) != (env.file, line)
        {
            self.emit(env, f, LinkKind::Field, line, alt.likely, &alt.why);
        }
    }

    fn find_attr(&mut self, class: SymId, name: &str) -> Val {
        for c in &self.order(class).classes {
            if let Some(val) = self.class_attrs(*c).get(name).filter(|v| !v.is_empty()) {
                return val.clone();
            }
        }
        Vec::new()
    }

    fn has_attr(&mut self, class: SymId, name: &str) -> bool {
        self.order(class).classes.iter().any(|c| self.class_attrs(*c).contains_key(name))
    }

    /// Values that the class itself sets, on the class or on `self`
    fn class_attrs(&mut self, class: SymId) -> Rc<HashMap<String, Val>> {
        let memo = Memo::Attrs(class);
        if self.attrs.contains_key(&class) {
            self.uses(memo);
            return self.class_attrs_inner(class);
        }
        self.begin();
        self.making_attrs.push(class);
        let found = self.class_attrs_inner(class);
        self.making_attrs.pop();
        self.end(memo);
        found
    }

    /// Whether the body of the class sets the name above this line, as `berth = 3` or `berth: int`.
    /// In `berth = berth` the second one is not yet the class's. In `berth: int` there is no
    /// second one, and the name on that line is the class's.
    fn sets_above(&self, class: SymId, name: &str, line: Line) -> bool {
        let sets = |stmt: &Stmt| match stmt {
            Stmt::Assign { targets, value, .. } => {
                targets.iter().any(|t| (t.line < line || t.line == line && value.is_none()) && matches!(&t.kind, ExprKind::Name(n) if n == name))
            }
            _ => false,
        };
        self.n.symbols[class].defs.iter().any(|d| matches!(d, Def::Class(c) if c.body.iter().any(sets)))
    }

    fn class_attrs_inner(&mut self, class: SymId) -> Rc<HashMap<String, Val>> {
        if let Some(known) = self.attrs.get(&class) {
            return known.clone();
        }
        self.attrs.insert(class, Rc::default());
        let n = self.n;
        let symbol = &n.symbols[class];
        let is_enum = symbol.defs.iter().any(|d| {
            matches!(d, Def::Class(c) if c.bases.iter().any(|b| last_name(&b.value).is_some_and(|n| n.ends_with("Enum"))))
        });
        let is_settings = self.is_settings(class);
        let mut attrs: HashMap<String, Val> = HashMap::default();
        let mut env = self.env(symbol.file, class);
        env.class = Some(class);
        env.object = Some(class);
        for def in &symbol.defs {
            let Def::Class(c) = def else { continue };
            env.class_body = Some(class);
            for stmt in &c.body {
                let Stmt::Assign { targets, hint, value } = stmt else { continue };
                let mut val = value.as_ref().map(|v| self.quiet(v, Role::Use, &mut env)).unwrap_or_default();
                if let Some(hint) = hint {
                    let step = self.step(&env, hint.line, "type hint");
                    val = better(because(self.hint(hint, &mut env), step, !self.checked(env.file)), val);
                }
                if is_enum {
                    val = one(Ty::Object(class));
                }
                if is_settings {
                    self.only_default(&mut val, targets, symbol.file);
                }
                let mut set = false;
                for target in targets {
                    if let ExprKind::Name(name) = &target.kind {
                        let step = self.step(&env, target.line, "set here");
                        merge(attrs.entry(name.clone()).or_default(), because(val.clone(), step, false));
                        set = true;
                    }
                }
                // The fields set so far are seen by the values of the next ones.
                if set {
                    self.attrs.insert(class, Rc::new(attrs.clone()));
                }
            }
            self.attrs.insert(class, Rc::new(attrs.clone()));
            let mut methods: Vec<&'a Function> = functions(&c.body);
            methods.sort_by_key(|f| !is_constructor(f));
            for f in methods {
                let Some(id) = n.symbol_of(f) else { continue };
                let mut inner = self.env(symbol.file, id);
                inner.class = Some(class);
                inner.object = Some(class);
                self.function_body(f, &mut inner);
                let added = !inner.attrs.is_empty();
                for (name, val) in inner.attrs.take() {
                    let old = attrs.entry(name).or_default();
                    // A type hint on the class says more than one value set later.
                    if !old.iter().any(|a| matches!(a.ty, Ty::Object(_))) || is_constructor(f) {
                        merge(old, val);
                    }
                }
                if added {
                    self.attrs.insert(class, Rc::new(attrs.clone()));
                }
            }
        }
        let attrs = Rc::new(attrs);
        self.attrs.insert(class, attrs.clone());
        attrs
    }

    // ---------- functions and variables ----------

    /// What calling a function gives back
    fn returned(&mut self, function: SymId, object: Option<SymId>) -> Val {
        self.returned_for(function, object, None)
    }

    /// What a function gives back when it is called with `count` arguments: in C# and Java, the
    /// overloads that take that many
    fn returned_for(&mut self, function: SymId, object: Option<SymId>, count: Option<usize>) -> Val {
        let memo = Memo::Returned(function, object, count);
        if self.returns.contains_key(&(function, object, count)) {
            self.uses(memo);
            return self.returned_for_inner(function, object, count);
        }
        self.begin();
        let found = self.returned_for_inner(function, object, count);
        self.end(memo);
        found
    }

    fn returned_for_inner(&mut self, function: SymId, object: Option<SymId>, count: Option<usize>) -> Val {
        let key = (function, object, count);
        if let Some(known) = self.returns.get(&key) {
            return known.clone().unwrap_or_default();
        }
        self.returns.insert(key, None);
        let n = self.n;
        let symbol = &n.symbols[function];
        let mut defs: Vec<&'a Function> =
            symbol.defs.iter().filter_map(|d| if let Def::Function(f) = d { Some(*f) } else { None }).collect();
        // Extensions of one name on other types, as `Source.buffer()` and `Sink.buffer()`: the one
        // whose receiver the object is.
        if let Some(object) = object
            && defs.iter().filter(|f| has_decorator(f, "extension")).count() > 1
        {
            let mut fitting = Vec::new();
            for f in &defs {
                let Some(hint) = f.params.first().and_then(|p| p.hint.as_ref()).filter(|_| has_decorator(f, "extension")) else { continue };
                let mut env = self.env(symbol.file, function);
                env.class = symbol.parent;
                let want = self.hint(hint, &mut env);
                if !want.is_empty() && self.fits(&Ty::Object(object), &want) {
                    fitting.push(*f);
                }
            }
            if !fitting.is_empty() {
                defs = fitting;
            }
        }
        // Kotlin: `body("x")` calls a method `body`, and not the getter of a property `body`.
        if count.is_some() && n.world.files[symbol.file].lang == Lang::Kotlin && defs.iter().any(|f| !is_property(f)) {
            defs.retain(|f| !is_property(f));
        }
        if let Some(count) = count
            && defs.iter().any(|f| takes(f, count))
        {
            defs.retain(|f| takes(f, count));
        }
        let first_is_property = defs.first().is_some_and(|f| is_property(f));
        // Overloads of typed code: one that writes what it gives back says the most.
        let typed = n.world.files[symbol.file].lang.spec().spaces;
        let f = match first_is_property {
            true => defs.first().copied(),
            false if typed => defs.iter().rev().find(|f| f.returns.is_some()).or(defs.last()).copied(),
            false => defs.last().copied(),
        };
        let mut val = Vec::new();
        if let Some(f) = f {
            let mut env = self.env(symbol.file, function);
            env.class = symbol.parent.filter(|p| n.symbols[*p].kind == Kind::Class);
            env.object = object.or(env.class);
            let says_nothing = matches!(&f.returns, Some(Expr { kind: ExprKind::Nothing, .. }));
            if let Some(hint) = &f.returns {
                let step = self.step(&env, hint.line, "return type");
                val = because(self.hint(hint, &mut env), step, !self.checked(env.file));
            }
            if (!informative(&val) || is_vague(&val)) && !says_nothing {
                self.function_body(f, &mut env);
                let given = match env.yielded.is_empty() {
                    true => env.given,
                    false => each(env.yielded),
                };
                val = better(val, because(given, Step { file: symbol.file, line: f.line, what: "returned here" }, false));
            }
        }
        self.returns.insert(key, Some(val.clone()));
        val
    }

    /// What a function gives to FastAPI or pytest, which also run one that uses `yield`.
    fn unwrapped(&mut self, function: SymId) -> Val {
        let val = self.returned(function, None);
        let is_generator = self.n.symbols[function]
            .defs
            .iter()
            .any(|d| matches!(d, Def::Function(f) if has_yield(&f.body)));
        match is_generator && val.iter().any(|a| matches!(a.ty, Ty::Each(_))) {
            true => items(&val),
            false => val,
        }
    }

    fn variable(&mut self, symbol: SymId) -> Val {
        let memo = Memo::Variable(symbol);
        if self.values.contains_key(&symbol) {
            self.uses(memo);
            return self.variable_inner(symbol);
        }
        self.begin();
        let found = self.variable_inner(symbol);
        self.end(memo);
        found
    }

    fn variable_inner(&mut self, symbol: SymId) -> Val {
        if let Some(known) = self.values.get(&symbol) {
            return known.clone().unwrap_or_default();
        }
        self.values.insert(symbol, None);
        let n = self.n;
        let s = &n.symbols[symbol];
        let mut env = self.env(s.file, symbol);
        // A field's value is worked out in its class, where the other fields are seen.
        if let Some(class) = s.parent.filter(|p| n.symbols[*p].kind == Kind::Class) {
            env.class = Some(class);
            env.object = Some(class);
            env.class_body = Some(class);
        }
        let mut val = Vec::new();
        for def in &s.defs {
            let Def::Value { hint, value } = def else { continue };
            let given = value.map(|v| self.quiet(v, Role::Use, &mut env)).unwrap_or_default();
            let hinted = match hint {
                Some(h) => because(self.hint(h, &mut env), self.step(&env, h.line, "type hint"), !self.checked(env.file)),
                None => Vec::new(),
            };
            merge(&mut val, better(hinted, given));
        }
        let val = because(val, Step { file: s.file, line: s.line, what: "assigned here" }, false);
        self.values.insert(symbol, Some(val.clone()));
        val
    }

    // ---------- expressions ----------

    /// Works out a value without recording anything.
    fn quiet(&mut self, e: &'a Expr, role: Role, env: &mut Env<'a>) -> Val {
        let emit = std::mem::replace(&mut env.emit, false);
        let val = self.expr(e, role, env);
        env.emit = emit;
        val
    }

    fn expr(&mut self, e: &'a Expr, role: Role, env: &mut Env<'a>) -> Val {
        let val = self.expr_of(e, role, env);
        as_settings(val, self.n.world.files[env.file].lang.spec().setting_sections)
    }

    fn expr_of(&mut self, e: &'a Expr, role: Role, env: &mut Env<'a>) -> Val {
        use ExprKind::*;
        match &e.kind {
            // Rust: a type parameter has the type of its trait, and is no use of it.
            Index(..) if !std::ptr::eq(crate::lang::rust::unbound(e), e) => self.quiet(crate::lang::rust::unbound(e), role, env),
            Name(name) => {
                let val = self.name(name, e.line, role, env);
                if role == Role::Use {
                    self.handed_on(&val, e.line, env);
                }
                val
            }
            Attr(base, name) => {
                let val = self.expr(base, Role::Base, env);
                let objects = self.n.world.files[env.file].lang.spec().setting_objects;
                let read = if role == Role::Callee { None } else { self.read_by_name(base, &val, objects, name, e.line, env) };
                let out = self.attr(val, name, e.line, role, env);
                match read {
                    Some(read) if out.is_empty() => read,
                    _ => out,
                }
            }
            // Rust and Kotlin: a block that runs in place gives what it returns.
            Call(function, args) if args.is_empty() && matches!(function.kind, Func(_)) => {
                let Func(f) = &function.kind else { unreachable!("matched above") };
                self.inline_function(f, env)
            }
            Call(function, args) => self.call(e, function, args, env),
            Index(base, keys) => {
                let val = self.expr(base, Role::Base, env);
                for k in keys {
                    self.expr(k, Role::Use, env);
                }
                let maps = self.n.world.files[env.file].lang.spec().setting_maps;
                let read = match &keys[..] {
                    [Expr { kind: Text(key), .. }] => self.read_by_name(base, &val, maps, key, base.line, env),
                    [Expr { kind: Name(param), .. }] => {
                        self.read_by_param(base, &val, maps, param, base.line, env);
                        None
                    }
                    _ => None,
                };
                let mut out = Vec::new();
                for alt in &val {
                    // `Repository[Ship]`
                    if let Ty::Class(c) = alt.ty {
                        self.emit(env, c, LinkKind::Ref, base.line, alt.likely, &alt.why);
                        out.push(alt.clone());
                    }
                }
                merge(&mut out, self.item(&val, "__getitem__", base.line, env));
                let key = match &keys[..] {
                    [Expr { kind: Int(i), .. }] => Some(*i),
                    _ => None,
                };
                let is_slice = matches!(&keys[..], [Expr { kind: Slice(_), .. }]);
                if let (Some(Ty::Outside(n)), [Expr { kind: Text(setting), .. }]) = (val.first().map(|a| &a.ty), &keys[..])
                    && self.n.world.files[env.file].lang.spec().setting_maps.contains(&n.as_str())
                {
                    return self.setting(setting, None, base.line, env);
                }
                merge(&mut out, at(&val, key, is_slice));
                // .NET: `config["Ships:Port"]`
                if let [Expr { kind: Text(key), .. }] = &keys[..] {
                    for alt in &val {
                        if let Ty::Settings(prefix) = &alt.ty {
                            merge(&mut out, self.section_read(&section(prefix, key), base.line, env));
                        }
                    }
                }
                match read {
                    Some(read) if out.is_empty() => read,
                    _ => out,
                }
            }
            Text(text) => known_text(text),
            Format(parts) => {
                let mut out = one(Ty::Text(crate::text::Text::default()));
                for part in parts {
                    let more = match part {
                        Part::Text(text) => one(Ty::Text(crate::text::Text::known(text))),
                        Part::Value(v) => {
                            let val = self.expr(v, Role::Use, env);
                            self.texts(v, &val, env)
                        }
                    };
                    out = join_texts(&out, &more);
                }
                out
            }
            Nothing => Vec::new(),
            Int(_) | Plain => outside("builtins.int"),
            Await(inner) => self.expr(inner, Role::Use, env),
            List(all) => {
                let mut inner = Vec::new();
                for item in all {
                    merge(&mut inner, self.expr(item, Role::Use, env));
                }
                each(inner)
            }
            Tuple(all) => {
                let inner: Vec<Val> = all.iter().map(|i| self.expr(i, Role::Use, env)).collect();
                if inner.iter().any(|v| depth(v) > 4) { Vec::new() } else { one(Ty::Tuple(inner)) }
            }
            Dict(pairs) => {
                let (mut keys, mut values) = (Vec::new(), Vec::new());
                let script = self.n.world.files[env.file].lang == Lang::TypeScript;
                let mut held: Vec<Val> = Vec::new();
                for (k, v) in pairs {
                    let val = self.expr(v, Role::Use, env);
                    if script {
                        held.push(val.clone());
                    }
                    match k {
                        Some(k) => {
                            merge(&mut keys, self.expr(k, Role::Use, env));
                            merge(&mut values, val);
                        }
                        None => merge(&mut values, at(&val, None, false)),
                    }
                }
                // An object of clients that a tool writes: each key keeps the client that was put there.
                let made = |v: &Val| v.iter().any(|a| matches!(&a.ty, Ty::Outside(name) if name.starts_with(crate::clients::MADE)));
                let key = |k: &Option<Expr>| match k.as_ref().map(|k| &k.kind) {
                    Some(ExprKind::Text(name) | ExprKind::Name(name)) => Some(name.clone()),
                    _ => None,
                };
                if held.iter().any(made) {
                    let keyed: Option<Vec<(String, Val)>> = pairs.iter().zip(held).map(|((k, _), val)| Some((key(k)?, val))).collect();
                    if let Some(keyed) = keyed {
                        return one(Ty::Keyed(keyed));
                    }
                }
                if depth(&values) > 4 { Vec::new() } else { one(Ty::Dict(keys, values)) }
            }
            Binary(op, left, right) => {
                let (left_side, right_side) = (left, right);
                let mut left = self.expr(left, Role::Use, env);
                // C#, Java and PHP: in `x instanceof Ship && x.sail()`, `x` is a Ship on the right.
                let known = if op == "and" && self.checked(env.file) { self.narrowed(left_side, env) } else { None };
                let before = known.and_then(|(name, val)| {
                    let layer = env.layers.last_mut()?;
                    let old = layer.slots.insert(name.clone(), Slot::Value(val));
                    Some((name, old))
                });
                let right = self.expr(right, Role::Use, env);
                if let Some((name, old)) = before
                    && let Some(layer) = env.layers.last_mut()
                {
                    match old {
                        Some(old) => layer.slots.insert(name, old),
                        None => layer.slots.remove(&name),
                    };
                }
                match op.as_str() {
                    // `"PORT" in os.environ`: a test, which reads the setting when the names are the settings
                    "in" | "not in" => {
                        let maps = self.n.world.files[env.file].lang.spec().setting_maps;
                        match &left_side.kind {
                            Text(key) => {
                                self.read_by_name(right_side, &right, maps, key, left_side.line, env);
                            }
                            Name(param) => self.read_by_param(right_side, &right, maps, param, left_side.line, env),
                            _ => {}
                        }
                        Vec::new()
                    }
                    "+" if is_text(&left, &right) => {
                        join_texts(&self.texts(left_side, &left, env), &self.texts(right_side, &right, env))
                    }
                    "%" if is_text(&left, &left) => with_gaps(&left, "%", env.file, self.n),
                    "or" | "|" => {
                        merge(&mut left, right);
                        left
                    }
                    "and" => right,
                    "+" if left.iter().all(|a| matches!(&a.ty, Ty::Text(t) if t.is_param())) => right,
                    _ => left
                        .into_iter()
                        .filter(|a| matches!(a.ty, Ty::Each(_) | Ty::Outside(_) | Ty::Result(_) | Ty::Answer(..) | Ty::Text(_)))
                        .collect(),
                }
            }
            Choice { yes, test, no } => {
                self.expr(test, Role::Use, env);
                let mut val = self.expr(yes, Role::Use, env);
                merge(&mut val, self.expr(no, Role::Use, env));
                val
            }
            Lambda(params, body) => {
                let mut layer = Layer::default();
                layer.locals = Rc::new(params.iter().map(|p| p.name.clone()).collect());
                for p in params {
                    let val = p.default.as_ref().map(|d| self.expr(d, Role::Use, env)).unwrap_or_default();
                    layer.slots.insert(p.name.clone(), Slot::Value(val));
                }
                env.layers.push(layer);
                let loading = std::mem::replace(&mut env.loading, false);
                self.expr(body, Role::Use, env);
                env.loading = loading;
                env.layers.pop();
                Vec::new()
            }
            Comprehension { shape, items: parts_out, parts } => {
                let mut layer = Layer::default();
                layer.locals = Rc::new(
                    parts
                        .iter()
                        .filter_map(|p| if let CompPart::For(t, _) = p { Some(target_names(t)) } else { None })
                        .flatten()
                        .map(|(n, _)| n.to_string())
                        .collect(),
                );
                env.layers.push(layer);
                for part in parts {
                    match part {
                        CompPart::For(target, over) => {
                            let val = self.expr(over, Role::Use, env);
                            self.set(target, items(&val), env);
                        }
                        CompPart::If(test) => {
                            self.expr(test, Role::Use, env);
                            if let Some((name, val)) = self.narrowed(test, env)
                                && let Some(layer) = env.layers.last_mut()
                            {
                                layer.slots.insert(name, Slot::Value(val));
                            }
                        }
                    }
                }
                let mut vals: Vec<Val> = parts_out.iter().map(|i| self.expr(i, Role::Use, env)).collect();
                env.layers.pop();
                let last = vals.pop().unwrap_or_default();
                match shape {
                    Shape::List => each(last),
                    Shape::Dict if depth(&last) > 4 => Vec::new(),
                    Shape::Dict => one(Ty::Dict(vals.pop().unwrap_or_default(), last)),
                }
            }
            Named(name, value) => {
                let val = self.expr(value, Role::Use, env);
                let layer = env.layers.iter_mut().rev().find(|l| l.locals.contains(name));
                if let Some(layer) = layer {
                    layer.slots.insert(name.clone(), Slot::Value(val.clone()));
                }
                val
            }
            Yield(value) => {
                if let Some(v) = value {
                    let val = self.expr(v, Role::Use, env);
                    merge(&mut env.yielded, val);
                }
                Vec::new()
            }
            Slice(parts) => {
                for p in parts {
                    self.expr(p, Role::Use, env);
                }
                Vec::new()
            }
            Other(parts) => {
                let vals: Vec<Val> = parts.iter().map(|p| self.expr(p, Role::Use, env)).collect();
                // Spring: `@Value("${ships.port:80}")`
                if let ([Expr { kind: Name(annotation), .. }, Expr { kind: Text(text), line, .. }, ..], Some(first)) = (&parts[..], vals.first())
                    && self.n.world.files[env.file].lang.spec().setting_annotations.contains(&annotation.as_str())
                    && !is_ours(first)
                {
                    self.placeholders(text, *line, env);
                }
                Vec::new()
            }
            Init(object, parts) => {
                let val = self.expr(object, Role::Use, env);
                for part in parts {
                    self.expr(&part.value, Role::Use, env);
                    let Some(name) = &part.name else { continue };
                    for alt in &val {
                        if let Ty::Object(class) | Ty::Class(class) = alt.ty
                            && self.find_member(class, name).is_none()
                        {
                            self.use_field(class, name, alt, part.value.line, env);
                        }
                    }
                }
                val
            }
            Cast(value, hint) => {
                let val = self.expr(value, Role::Use, env);
                // PowerBuilder's `parent` is an object of the class around, and names no class.
                let parent = self.n.world.files[env.file].lang == Lang::PowerBuilder && matches!(&value.kind, Other(v) if v.is_empty());
                if !parent {
                    self.type_use(hint, env);
                }
                let hinted = because(self.hint(hint, env), self.step(env, hint.line, "type hint"), !self.checked(env.file));
                better(hinted, val)
            }
            Func(f) => {
                let gives = self.inline_function(f, env);
                // Rust: a closure that is kept, as `let make = || Ship::new();`, gives what it
                // gives back when it is called.
                match self.n.world.files[env.file].lang {
                    Lang::Rust => gives
                        .into_iter()
                        .map(|a| Alt { ty: Ty::Method(Box::new(a.ty), crate::lang::rust::CALLED.into()), ..a })
                        .collect(),
                    // A function of a page that gives the answer of a web call, as the one that a
                    // query or `then` gets
                    Lang::TypeScript => gives
                        .into_iter()
                        .filter(|a| matches!(a.ty, Ty::Answer(..)))
                        .map(|a| Alt { ty: Ty::Method(Box::new(a.ty), GIVES.into()), ..a })
                        .collect(),
                    _ => Vec::new(),
                }
            }
            Require(spec) => {
                let place = self.n.module(env.file, 0, spec);
                self.import(env, self.required(env.file, &place), spec, e.line);
                let Where::Found(found) = place else { return Vec::new() };
                self.found(found, Role::Base, e.line, env)
            }
        }
    }

    /// A function written inside an expression. It sees the names around it, and its `return`
    /// belongs to it alone.
    fn inline_function(&mut self, f: &'a Function, env: &mut Env<'a>) -> Val {
        let mut layer = Layer { locals: Rc::new(locals(f, self.declares(env.file))), ..Layer::default() };
        let mut known = std::mem::take(&mut env.lambda).into_iter();
        if let Some(receiver) = env.receiver.take() {
            layer.slots.insert("this".into(), Slot::Value(receiver));
            layer.receiver = true;
        }
        for p in &f.params {
            let mut val = known.next().unwrap_or_default();
            if let Some(hint) = &p.hint {
                self.type_use(hint, env);
                val = because(self.hint(hint, env), self.step(env, hint.line, "type hint"), !self.checked(env.file));
            }
            if let Some(default) = &p.default {
                let given = self.expr(default, Role::Use, env);
                val = better(val, given);
            }
            if p.spread {
                val = Vec::new();
            }
            layer.slots.insert(p.name.clone(), Slot::Value(val));
        }
        let given = std::mem::take(&mut env.given);
        let yielded = std::mem::take(&mut env.yielded);
        let loading = std::mem::replace(&mut env.loading, false);
        let class_body = env.class_body.take();
        let ruby_block = env.ruby_block;
        if self.n.world.files[env.file].lang == Lang::Ruby && class_body.is_some() {
            env.ruby_block = class_body;
        }
        let waiting = std::mem::take(&mut env.waiting);
        env.layers.push(layer);
        self.hoist(&f.body, env);
        self.block(&f.body, env);
        // Functions defined inside it, which see its names
        for (id, inner) in std::mem::replace(&mut env.waiting, waiting) {
            let mut inside = env.clone();
            inside.from = id;
            inside.sends.clear();
            self.function_body(inner, &mut inside);
            env.sends.extend(inside.sends);
        }
        env.layers.pop();
        let returned = std::mem::replace(&mut env.given, given);
        env.yielded = yielded;
        env.loading = loading;
        env.class_body = class_body;
        env.ruby_block = ruby_block;
        returned
    }

    /// In TypeScript a function can be called above the line that defines it.
    fn hoist(&mut self, body: &'a [Stmt], env: &mut Env<'a>) {
        if self.n.world.files[env.file].lang == Lang::Python {
            return;
        }
        for stmt in body {
            if let Stmt::Function(f) = stmt
                && let Some(id) = self.n.symbol_of(f)
            {
                self.bind_definition(env, &f.name, id);
            }
        }
    }

    /// Records the uses in a type hint
    fn type_use(&mut self, hint: &'a Expr, env: &mut Env<'a>) {
        let typing = std::mem::replace(&mut env.typing, self.n.world.files[env.file].lang.spec().spaces);
        self.expr(hint, Role::Use, env);
        env.typing = typing;
    }

    fn name(&mut self, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Val {
        let sharp = self.n.world.files[env.file].lang.spec().spaces;
        // Java keeps the names of methods apart from those of variables: `reader(s)` calls a
        // method even where a variable `reader` is declared.
        let java = self.n.world.files[env.file].lang.spec().methods_apart;
        let kotlin = self.n.world.files[env.file].lang == Lang::Kotlin;
        let rust = self.n.world.files[env.file].lang == Lang::Rust;
        let layers = if java && role == Role::Callee { &env.layers[..0] } else { &env.layers[..] };
        let symbols = &self.n.symbols;
        let is_class = |slot: &Slot| match slot {
            Slot::Value(val) => !val.is_empty() && val.iter().all(|a| matches!(a.ty, Ty::Class(_))),
            Slot::Bound(found) => found.iter().any(|f| matches!(f.target, Target::Symbol(s) if symbols[s].kind == Kind::Class)),
        };
        for layer in layers.iter().rev() {
            // A type is no variable: in C# and Java only a class declared in a function counts.
            let slot = layer.slots.get(name).filter(|s| !(sharp && env.typing) || is_class(s));
            match slot {
                Some(Slot::Value(val)) => return val.clone(),
                Some(Slot::Bound(found)) => {
                    let found = found.clone();
                    return self.found(found, role, line, env);
                }
                // Kotlin: `val client = client.newBuilder()` reads the `client` around, as a local
                // counts from where it is declared.
                // Rust: `let ov = ov(...)` calls the function `ov` around.
                None if layer.locals.contains(name) && !(sharp && env.typing) && !kotlin && !rust => return Vec::new(),
                None => {}
            }
        }
        // In PHP a method is always called through `$this` or the class, and in Go through its
        // receiver. In PowerBuilder a type can be a structure of the object.
        let lang = self.n.world.files[env.file].lang;
        // Ruby: `self` in the code of a class is the class, and a constant is looked up the way
        // Ruby does.
        if lang == Lang::Ruby && name == crate::lang::ruby::SELF {
            return env.class_body.or(env.ruby_block).map(|c| one(Ty::Class(c))).unwrap_or_default();
        }
        if lang == Lang::Ruby && crate::lang::ruby::is_constant(name) {
            let found = self.ruby_const(env, name);
            return self.found(found, role, line, env);
        }
        // Ruby: in a block that runs on a class, as `Class.new(Ship) do ... end`, a name that is
        // no variable is a method of the class.
        if lang == Lang::Ruby
            && let Some(class) = env.ruby_block
            && (self.ruby_class_method(class, name).is_some() || self.find_member(class, name).is_some())
        {
            return self.attr(one(Ty::Class(class)), name, line, role, env);
        }
        if matches!(lang, Lang::Kotlin | Lang::Dart)
            && !env.typing
            && let Some(val) = self.receiver_member(name, line, role, env)
        {
            return val;
        }
        // Kotlin: a type may be a class inside this class or one around it, as `Builder` in
        // `Ship.Builder`.
        if lang == Lang::Kotlin && env.typing {
            let mut around = env.class_body.or(env.class);
            while let Some(c) = around.filter(|c| self.n.symbols[*c].kind == Kind::Class) {
                if let Some(member) = self.n.member(c, name).filter(|m| self.n.symbols[*m].kind == Kind::Class) {
                    let found = vec![Found { target: Target::Symbol(member), likely: false, steps: Vec::new() }];
                    return self.found(found, role, line, env);
                }
                if self.n.symbols[c].name() == name {
                    let found = vec![Found { target: Target::Symbol(c), likely: false, steps: Vec::new() }];
                    return self.found(found, role, line, env);
                }
                around = self.n.symbols[c].parent;
            }
        }
        if lang.spec().members_bare
            && (!env.typing || lang == Lang::PowerBuilder)
            && let Some(class) = env.class_body.or(env.class)
            && let Some(val) = self.implicit_member(class, name, line, role, env)
        {
            // What this function set the field to, when it did. A method of the same name is no field.
            let set = match role {
                Role::Callee => None,
                _ => env.layers.last().and_then(|l| l.narrowed.get(name)).filter(|v| !v.is_empty()).cloned(),
            };
            return match set {
                Some(set) if self.names_field(class, name, role, env) => set,
                _ => val,
            };
        }
        // Swift: in a method, a name that the class does not have can be a member of an extension
        // of a type that `self` is, as `expectTied(...)` in a class that is an `XCTestCase`.
        if lang == Lang::Swift
            && !env.typing
            && let Some(val) = self.self_extension(name, line, role, env)
        {
            return val;
        }
        if let Some(class) = env.class_body.filter(|_| self.n.world.files[env.file].lang == Lang::Python) {
            if let Some(member) = self.n.member(class, name) {
                let found = vec![Found { target: Target::Symbol(member), likely: false, steps: Vec::new() }];
                return self.found(found, role, line, env);
            }
            // A name that the body of the class sets on a line above is the class's own, whatever
            // was worked out before this line was read. While the fields are being worked out, the
            // ones set so far are seen.
            if self.sets_above(class, name, line) {
                let attrs = match self.making_attrs.contains(&class) {
                    true => {
                        self.uses(Memo::Attrs(class));
                        self.attrs.get(&class).cloned().unwrap_or_default()
                    }
                    false => self.class_attrs(class),
                };
                if let Some(val) = attrs.get(name) {
                    return val.clone();
                }
            }
        }
        let mut found = self.lookup(env, name, line);
        // Java and Kotlin: a type is never a function, as `fun String(...)`.
        if env.typing && lang.spec().java_types {
            let symbols = &self.n.symbols;
            let is_function = |f: &Found| matches!(f.target, Target::Symbol(s) if matches!(symbols[s].kind, Kind::Function | Kind::Method));
            let functions = found.iter().any(is_function);
            found.retain(|f| !is_function(f));
            // Kotlin: `import a.internal.Ship` of a function that makes ships leaves the type
            // `Ship` of this package.
            if found.is_empty() && functions {
                found = self.n.lookup_class(env.file, name);
            }
        }
        // Ruby: a method written outside any class can be called from any code.
        if found.is_empty() && lang == Lang::Ruby {
            found = self.ruby_top(env, name);
        }
        // C: a function that no header the file includes declares is still the program's one.
        if found.is_empty() && lang.spec().includes && !self.n.is_builtin(env.file, name) {
            found = self.n.c_global(env.file, name);
        }
        if found.is_empty() && self.n.is_builtin(env.file, name) {
            return outside(&format!("builtins.{name}"));
        }
        // Dart: in an extension, a name that no code around declares can be another extension of
        // the same object, as `log` in `extension Words on Subject<String>`. Not in Kotlin, where
        // the extensions that the code sees are found by name already, and any other is one the
        // code cannot call, as a private one inside an object.
        if found.is_empty()
            && lang == Lang::Dart
            && !env.typing
            && let Some(val) = self.receiver_extension(name, line, role, env)
        {
            return val;
        }
        // C#: a name that no code read declares comes from .NET or a package.
        if found.is_empty() && sharp {
            return outside(plain_name(name));
        }
        self.found(found, role, line, env)
    }

    /// C#: a name inside a class can be a member of it, or of a class around it, without `this.`
    fn implicit_member(&mut self, class: SymId, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Option<Val> {
        let count = env.calling.take();
        // PowerBuilder: a control is a class and a variable of the same name. The class of the
        // window around wins over what a script of a control sets on itself.
        let pb = self.n.world.files[env.file].lang == Lang::PowerBuilder;
        let kotlin = self.n.world.files[env.file].lang == Lang::Kotlin;
        for members_first in [pb, false] {
            let mut around = Some(class);
            while let Some(c) = around.filter(|c| self.n.symbols[*c].kind == Kind::Class) {
                // PowerBuilder: a function of this class that takes other arguments is not the one,
                // unless one of the same name that an ancestor writes takes them.
                let fits = |m: SymId| count.is_none_or(|n| self.n.symbols[m].defs.iter().any(|d| !matches!(d, Def::Function(f) if !takes(f, n))));
                let order = self.order(c);
                let fitting = order.classes.iter().filter_map(|k| self.n.member(*k, name)).any(fits);
                // Kotlin: a method that takes other arguments is not the one, and the call is of
                // a function around, as an imported one.
                let misfit = kotlin && count.is_some() && !fitting && order.classes.iter().any(|k| self.n.member(*k, name).is_some());
                if fitting || !members_first && !misfit && self.has_attr(c, name) {
                    let this = env.layers.iter().rev().find_map(|l| match l.slots.get("this") {
                        Some(Slot::Value(v)) if c == class => Some(v.clone()),
                        _ => None,
                    });
                    let base = this.filter(|v| !v.is_empty()).unwrap_or_else(|| one(Ty::Class(c)));
                    // A field of the class itself, without `this`: the code does not name the class.
                    if let [Alt { ty: Ty::Class(_), .. }] = &base[..]
                        && self.names_field(c, name, role, env)
                        && self.inner_control(c, name).is_none()
                    {
                        let alt = base[0].clone();
                        self.use_field(c, name, &alt, line, env);
                        let val = self.find_attr(c, name);
                        let outside = val.is_empty() && self.order(c).outside;
                        return Some(if outside { one(Ty::Result("a parent class".into())) } else { val });
                    }
                    return Some(self.attr(base, name, line, role, env));
                }
                // Java: an anonymous or local class sees the members of the class around its method.
                around = self.n.symbols[c].parent;
                while let Some(f) = around.filter(|f| matches!(self.n.symbols[*f].kind, Kind::Function | Kind::Method)) {
                    around = self.n.symbols[f].parent;
                }
            }
        }
        None
    }

    /// Rust: a method that the type of an object does not have, but that it has as an iterator,
    /// with a method `next`, or as what an `Option` or a `RefCell` holds
    fn rust_method(&mut self, class: SymId, name: &str) -> Option<Val> {
        if crate::lang::rust::is_adapter(name)
            && let Some(next) = self.find_member(class, "next")
        {
            let item = self.returned(next, Some(class));
            return Some(one(Ty::Method(Box::new(Ty::Each(item)), name.to_string())));
        }
        let held = crate::lang::rust::passes_through(name) || crate::lang::rust::maps(name) || crate::lang::rust::is_adapter(name);
        held.then(|| one(Ty::Method(Box::new(Ty::Object(class)), name.to_string())))
    }

    /// Rust: what a loop goes over: an iterator gives what its `next` gives, a map its pairs
    fn iterable(&mut self, val: Val) -> Val {
        let mut out = Vec::new();
        for alt in val {
            let got = match &alt.ty {
                Ty::Object(c) => {
                    let c = *c;
                    if let Some(next) = self.find_member(c, "next") {
                        each(self.returned(next, Some(c)))
                    } else if let Some(into) = self.find_member(c, "into_iter").or_else(|| self.find_member(c, "iter")) {
                        let inner = self.returned(into, Some(c));
                        let mut done = Vec::new();
                        for a in inner {
                            match a.ty {
                                Ty::Object(i) if i != c => match self.find_member(i, "next") {
                                    Some(next) => merge(&mut done, each(self.returned(next, Some(i)))),
                                    None => done.push(a),
                                },
                                _ => done.push(a),
                            }
                        }
                        done
                    } else {
                        vec![alt.clone()]
                    }
                }
                Ty::Dict(k, v) => each(one(Ty::Tuple(vec![k.clone(), v.clone()]))),
                _ => vec![alt.clone()],
            };
            merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
        }
        out
    }

    /// Kotlin: of the extension functions that a name without an object can mean, the ones whose
    /// type fits what `this` is there, as `commonToString` in a method of `ByteString` when each of
    /// `ByteString`, `Path` and `Buffer` has an extension of that name
    fn by_receiver(&mut self, callee: Val, env: &Env<'a>) -> Val {
        let n = self.n;
        // Only extensions: a class may also have a method of the name, as `check(x)` beside
        // `Ship.check()`.
        let is_extension = |f: SymId| {
            n.symbols[f].defs.iter().all(|d| matches!(d, Def::Function(f) if has_decorator(f, "extension")))
        };
        if !callee.iter().any(|a| matches!(a.ty, Ty::Function(f, _) if is_extension(f))) {
            return callee;
        }
        let mut receivers: Val = Vec::new();
        for layer in &env.layers {
            if let Some(Slot::Value(v)) = layer.slots.get("this") {
                merge(&mut receivers, v.clone());
            }
        }
        if let Some(c) = env.class {
            merge(&mut receivers, one(Ty::Object(c)));
        }
        // A receiver that is not known may be the one.
        if receivers.iter().any(|r| !matches!(r.ty, Ty::Object(_) | Ty::Class(_)))
            || env.layers.iter().any(|l| l.receiver && matches!(l.slots.get("this"), Some(Slot::Value(v)) if v.is_empty()))
        {
            return callee;
        }
        let mut kept = Vec::new();
        for alt in &callee {
            let fits = match alt.ty {
                Ty::Function(f, _) if is_extension(f) => {
                    let want = self.receiver(f);
                    !want.is_empty() && receivers.iter().any(|r| self.fits(&r.ty, &want) || matches!(r.ty, Ty::Object(c) if self.outside_fits(c, f)))
                }
                _ => true,
            };
            if fits {
                kept.push(alt.clone());
            }
        }
        kept
    }

    /// Kotlin: a member of the nearest receiver that has one of this name, as `sail` in
    /// `ship.apply { sail() }`
    fn receiver_member(&mut self, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Option<Val> {
        let receivers: Vec<Val> = env
            .layers
            .iter()
            .rev()
            .filter(|l| l.receiver)
            .filter_map(|l| match l.slots.get("this") {
                Some(Slot::Value(v)) => Some(v.clone()),
                _ => None,
            })
            .collect();
        for val in receivers {
            let has = val.iter().any(|a| match a.ty {
                Ty::Object(c) | Ty::Class(c) => self.find_member(c, name).is_some() || self.has_attr(c, name),
                _ => false,
            });
            if has {
                return Some(self.attr(val, name, line, role, env));
            }
        }
        None
    }

    /// Swift: the members of this name of the extensions that `self` has, which code in a method
    /// names without `self.`
    fn self_extension(&mut self, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Option<Val> {
        let this = env.layers.iter().rev().find_map(|l| match l.slots.get("this") {
            Some(Slot::Value(v)) => Some(v.clone()),
            _ => None,
        })?;
        let mut out = Vec::new();
        for alt in &this {
            out.extend(self.extension(alt, name, line, role, env).unwrap_or_default());
        }
        (!out.is_empty()).then_some(out)
    }

    /// Dart: an extension of the nearest receiver that has one of this name
    fn receiver_extension(&mut self, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Option<Val> {
        let receivers: Vec<Val> = env
            .layers
            .iter()
            .rev()
            .filter(|l| l.receiver)
            .filter_map(|l| match l.slots.get("this") {
                Some(Slot::Value(v)) => Some(v.clone()),
                _ => None,
            })
            .collect();
        for val in receivers {
            let mut out = Vec::new();
            for alt in &val {
                out.extend(self.extension(alt, name, line, role, env).unwrap_or_default());
            }
            if !out.is_empty() {
                return Some(out);
            }
        }
        None
    }

    /// C#: `items.Where(...)` calls an extension method, a static method of another class that
    /// takes the object as its first parameter. It counts only when that parameter's type fits the
    /// object and the file sees its namespace.
    fn extension(&mut self, alt: &Alt, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Option<Val> {
        let candidates = self.n.extensions.get(name)?.clone();
        let object = match alt.ty {
            Ty::Object(class) => {
                if self.find_member(class, name).is_some() || self.has_attr(class, name) {
                    return None;
                }
                Some(class)
            }
            Ty::Outside(_) | Ty::Each(_) | Ty::Dict(..) | Ty::Text(_) => None,
            _ => return None,
        };
        let mut found = Vec::new();
        let kotlin = self.n.world.files[env.file].lang == Lang::Kotlin;
        for method in candidates {
            let Some(static_class) = self.n.symbols[method].parent else { continue };
            // Kotlin: an extension of the file's package, of an `import *`, or imported by name
            let seen = match kotlin {
                true => self.n.sees(env.file, method) || self.n.lookup(env.file, name).iter().any(|f| f.target == Target::Symbol(method)),
                false => self.n.sees(env.file, static_class),
            };
            if !seen {
                continue;
            }
            let receiver = self.receiver(method);
            if self.fits(&alt.ty, &receiver) || object.is_some_and(|c| self.outside_fits(c, method)) {
                found.push(method);
            }
        }
        // The nearest code wins: the file's own project, then the projects it refers to.
        let near = |m: &SymId| self.n.nearness(env.file, self.n.symbols[*m].file);
        let best = found.iter().map(near).min()?;
        found.retain(|m| near(m) == best);
        let likely = alt.likely || found.len() > 1 && found.iter().any(|f| self.n.symbols[*f].qual != self.n.symbols[found[0]].qual);
        let mut out = Vec::new();
        for method in found {
            // A property gives its value, as the property of a class does. Where extensions of one
            // name are both, as Kotlin's `val Mast.stay` and `fun Sail.stay(mast)`, a call calls
            // the function.
            let defs = &self.n.symbols[method].defs;
            let property = defs.iter().any(|d| matches!(d, Def::Function(f) if is_property(f)));
            let function = defs.iter().any(|d| matches!(d, Def::Function(f) if !is_property(f)));
            if property && !(role == Role::Callee && function) {
                self.emit(env, method, LinkKind::Ref, line, likely, &alt.why);
                out.extend(self.returned(method, object).into_iter().map(|a| Alt { likely: a.likely || likely, ..a }));
                continue;
            }
            if role != Role::Callee {
                self.emit(env, method, LinkKind::Ref, line, likely, &alt.why);
            }
            out.push(Alt { ty: Ty::Function(method, object), likely, why: alt.why.clone() });
        }
        Some(out)
    }

    /// Rust: the method of a trait in scope that a value of a type outside the code calls, as
    /// `bytes.find_byte(b'a')` with `use bstr::ByteSlice`. The trait must be one that such a type
    /// has, and the method none that the standard library gives the value itself.
    fn trait_method(&mut self, alt: &Alt, name: &str, env: &Env<'a>) -> Option<Val> {
        use crate::lang::rust::NAMELESS;
        // The types that the value may be, as the `impl` blocks name them. An empty name stands
        // for a block for every type.
        let (object, types): (Option<SymId>, Vec<&str>) = match &alt.ty {
            Ty::Object(class) if self.find_member(*class, name).is_none() && !self.order(*class).outside => (Some(*class), vec![""]),
            Ty::Outside(path) => (None, vec![path.rsplit('.').next().unwrap_or(path), ""]),
            Ty::Each(_) => (None, vec![NAMELESS, "Vec", "VecDeque", ""]),
            Ty::Dict(..) => (None, vec!["HashMap", "BTreeMap", ""]),
            Ty::Text(_) => (None, vec!["str", "String"]),
            Ty::Tuple(_) => (None, vec![NAMELESS]),
            _ => return None,
        };
        if crate::lang::rust::is_std_method(name) {
            return None;
        }
        let n = self.n;
        // How well each trait fits: a block for the very type, then one for every type
        let fit = |t: SymId| {
            let has = self.outside_traits.get(&t)?;
            types.iter().filter(|ty| has.contains(ty)).map(|ty| if ty.is_empty() { 1 } else { 2 }).max()
        };
        let candidates: Vec<(SymId, usize)> = n
            .extensions
            .get(name)?
            .iter()
            .filter_map(|m| {
                let t = n.symbols[*m].parent?;
                let f = fit(t)?;
                n.rust_sees(env.file, t).then_some((*m, f))
            })
            .collect();
        let best = candidates.iter().map(|c| c.1).max()?;
        let found: Vec<SymId> = candidates.into_iter().filter(|c| c.1 == best).map(|c| c.0).collect();
        // Two traits that fit as well: the code does not say which, and the compiler would not
        // take either.
        if found.len() != 1 {
            return None;
        }
        Some(found.into_iter().map(|m| Alt { ty: Ty::Function(m, object), likely: alt.likely, why: alt.why.clone() }).collect())
    }

    /// C# and Java: the method that a call with `count` arguments runs, when `method` has no
    /// overload that takes them: the same method of a parent class that does. None when that is
    /// outside the code.
    fn overload(&mut self, method: SymId, object: Option<SymId>, count: usize) -> Option<SymId> {
        let n = self.n;
        let fits = |m: SymId| n.symbols[m].defs.iter().any(|d| !matches!(d, Def::Function(f) if !takes(f, count)));
        // Go has no overloads.
        if fits(method) || n.symbols[method].kind != Kind::Method || n.world.files[n.symbols[method].file].lang == Lang::Go {
            return Some(method);
        }
        let Some(owner) = n.symbols[method].parent else { return Some(method) };
        let start = object.filter(|o| n.symbols[*o].kind == Kind::Class).unwrap_or(owner);
        let order = self.order(start);
        let name = n.symbols[method].name().to_string();
        let mut after = false;
        for &c in &order.classes {
            after |= c == owner;
            if !after || c == owner {
                continue;
            }
            if let Some(m) = n.member(c, &name)
                && n.symbols[m].kind == Kind::Method
                && fits(m)
            {
                return Some(m);
            }
        }
        // A parent from outside the code, as `Writer.write(int)`, or code that is not complete.
        // PowerBuilder's own classes have no events of the code, which `TriggerEvent` calls
        // without arguments.
        let pb = n.world.files[n.symbols[method].file].lang == Lang::PowerBuilder;
        if order.outside && !pb { None } else { Some(method) }
    }

    /// C#: what the parameters of a function written as an argument get, from the method it is
    /// given to: the things of a list for LINQ, or the parameter's type, as `Action<Options>`
    fn lambda_params(&mut self, callee: &Val, at: usize, arg: &Arg, through: bool, kotlin: bool, own: Option<ItemsOf>) -> Vec<Val> {
        for alt in callee {
            match &alt.ty {
                Ty::Method(container, name) => {
                    // What the language says its own lists and maps pass, as Dart's `where`
                    if let Some(items) = own.and_then(|f| f(container, name)) {
                        return items;
                    }
                    if let Some(items) = crate::lang::kotlin::passes_items(container, name).filter(|_| kotlin) {
                        return items;
                    }
                    if let Some(items) = crate::lang::java::passes_items(container, name) {
                        return items;
                    }
                    if let Some(items) = crate::lang::rust::passes_items(container, name) {
                        return items;
                    }
                    if let Ty::Each(items) = &**container
                        && crate::lang::csharp::passes_items(name)
                    {
                        return vec![items.clone()];
                    }
                }
                // Kotlin: an extension of a scope function's name, as `okio.use`, passes the object.
                Ty::Function(f, Some(object))
                    if kotlin && crate::lang::kotlin::is_scope_function(self.n.symbols[*f].name()) && !crate::lang::kotlin::gives_this(self.n.symbols[*f].name()) =>
                {
                    return vec![one(Ty::Object(*object))];
                }
                Ty::Function(f, _) => {
                    let n = self.n;
                    // Overloads share a symbol: the first that takes a function here
                    for def in &n.symbols[*f].defs {
                        let Def::Function(def) = def else { continue };
                        let extension = def.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "extension"));
                        let skip = usize::from(def.params.first().is_some_and(|p| p.name == "this") || extension && through);
                        let param = match &arg.name {
                            Some(name) => def.params.iter().find(|p| &p.name == name),
                            None => def.params.get(at + skip),
                        };
                        let Some(hint) = param.and_then(|p| p.hint.as_ref()) else { continue };
                        let mut inner = self.env(n.symbols[*f].file, *f);
                        inner.class = n.symbols[*f].parent;
                        let got = self.delegate_params(hint, &mut inner);
                        if !got.is_empty() {
                            return got;
                        }
                    }
                }
                _ => {}
            }
        }
        Vec::new()
    }

    /// Kotlin: what a lambda given as an argument gets as `this`: the object of `apply` and `run`,
    /// the first argument of `with`, or the receiver of the function type of the parameter, as
    /// `Ship` in `fun build(block: Ship.() -> Unit)`
    fn lambda_receiver(&mut self, function: &'a Expr, callee: &Val, at: usize, arg: &Arg, through: bool, given: &[Val]) -> Option<Val> {
        if let ExprKind::Name(name) = &function.kind
            && name == "with"
            && at == 1
        {
            return given.first().cloned();
        }
        for alt in callee {
            match &alt.ty {
                Ty::Method(container, name) if crate::lang::kotlin::gives_this(name) => return Some(one((**container).clone())),
                Ty::Function(f, _) => {
                    let n = self.n;
                    for def in &n.symbols[*f].defs {
                        let Def::Function(def) = def else { continue };
                        let extension = def.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "extension"));
                        let skip = usize::from(def.params.first().is_some_and(|p| p.name == "this") || extension && through);
                        let param = match &arg.name {
                            Some(name) => def.params.iter().find(|p| &p.name == name),
                            None => def.params.get(at + skip),
                        };
                        let Some(Expr { kind: ExprKind::Index(base, keys), .. }) = param.and_then(|p| p.hint.as_ref()).map(crate::lang::rust::unbound) else { continue };
                        let is_function_type = matches!(&base.kind, ExprKind::Name(n) if n == crate::lang::kotlin::FUNCTION_TYPE);
                        let Some(receiver) = keys.first().filter(|r| is_function_type && !matches!(r.kind, ExprKind::Nothing)) else { continue };
                        let mut inner = self.env(n.symbols[*f].file, *f);
                        inner.class = n.symbols[*f].parent;
                        return Some(self.hint(receiver, &mut inner));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// `Action<A, B>`, `Func<A, B, Result>` and `Expression<Func<A, bool>>`: the types of the
    /// parameters
    fn delegate_params(&mut self, hint: &'a Expr, env: &mut Env<'a>) -> Vec<Val> {
        let ExprKind::Index(base, keys) = &hint.kind else { return Vec::new() };
        let ExprKind::Name(name) = &base.kind else { return Vec::new() };
        match plain_name(name) {
            "Expression" => keys.first().map(|k| self.delegate_params(k, env)).unwrap_or_default(),
            "Action" => keys.iter().map(|k| self.hint(k, env)).collect(),
            "Func" => keys[..keys.len().saturating_sub(1)].iter().map(|k| self.hint(k, env)).collect(),
            // Kotlin: `A.(B, C) -> D` gives the lambda a `B` and a `C`.
            crate::lang::kotlin::FUNCTION_TYPE => keys[1.min(keys.len())..keys.len().saturating_sub(1)].iter().map(|k| self.hint(k, env)).collect(),
            // Java: `Consumer<A>`, `BiFunction<A, B, R>`, `Comparator<A>`
            n => match crate::lang::java::delegate_params(n) {
                Some(from) => from.iter().map(|i| keys.get(*i).map(|k| self.hint(k, env)).unwrap_or_default()).collect(),
                None => Vec::new(),
            },
        }
    }

    /// C#: the type of the first parameter of an extension method. Empty when it is a type parameter.
    fn receiver(&mut self, method: SymId) -> Val {
        let memo = Memo::Receiver(method);
        if self.receivers.contains_key(&method) {
            self.uses(memo);
            return self.receiver_inner(method);
        }
        self.begin();
        let found = self.receiver_inner(method);
        self.end(memo);
        found
    }

    fn receiver_inner(&mut self, method: SymId) -> Val {
        if let Some(known) = self.receivers.get(&method) {
            return known.clone();
        }
        self.receivers.insert(method, Vec::new());
        let n = self.n;
        let mut val = Vec::new();
        for def in &n.symbols[method].defs {
            let Def::Function(f) = def else { continue };
            let Some(hint) = f.params.first().and_then(|p| p.hint.as_ref()) else { continue };
            let mut env = self.env(n.symbols[method].file, method);
            env.class = n.symbols[method].parent;
            let got = self.hint(hint, &mut env);
            merge(&mut val, got);
        }
        self.receivers.insert(method, val.clone());
        val
    }

    /// The names of the types outside the code that an extension method extends, as `Sequence`
    /// for a member of Swift's `extension Sequence` or Kotlin's `fun <T> Iterable<T>.tally()`
    fn outside_receivers(&mut self, method: SymId) -> Rc<Vec<String>> {
        let memo = Memo::OutsideReceivers(method);
        if self.outside_receivers.contains_key(&method) {
            self.uses(memo);
            return self.outside_receivers_inner(method);
        }
        self.begin();
        let found = self.outside_receivers_inner(method);
        self.end(memo);
        found
    }

    fn outside_receivers_inner(&mut self, method: SymId) -> Rc<Vec<String>> {
        if let Some(known) = self.outside_receivers.get(&method) {
            return known.clone();
        }
        let n = self.n;
        let mut names = Vec::new();
        for def in &n.symbols[method].defs {
            let Def::Function(f) = def else { continue };
            let Some(mut hint) = f.params.first().and_then(|p| p.hint.as_ref()) else { continue };
            // `Iterable<T>` extends every `Iterable`.
            if let ExprKind::Index(base, _) = &hint.kind {
                hint = base;
            }
            let mut env = self.env(n.symbols[method].file, method);
            env.class = n.symbols[method].parent;
            for found in self.place(hint, &env) {
                if let Target::Outside(name) = found.target
                    && !names.contains(&name)
                {
                    names.push(name);
                }
            }
        }
        let names = Rc::new(names);
        self.outside_receivers.insert(method, names.clone());
        names
    }

    /// Whether an object of the class is of a type outside the code that an extension method
    /// extends, as a `struct Queue: Sequence` for a member of `extension Sequence`: the class, or
    /// a class above it, names that type as a parent.
    fn outside_fits(&mut self, class: SymId, method: SymId) -> bool {
        let order = self.order(class);
        if order.outside_parents.is_empty() {
            return false;
        }
        let wanted = self.outside_receivers(method);
        order.outside_parents.iter().any(|have| wanted.iter().any(|want| same_outside(have, want)))
    }

    fn fits(&mut self, object: &Ty, receiver: &Val) -> bool {
        if receiver.is_empty() {
            return true;
        }
        let last = |n: &str| n.rsplit('.').next().unwrap_or(n).to_string();
        receiver.iter().any(|r| match (object, &r.ty) {
            (Ty::Object(c), Ty::Object(want)) => self.order(*c).classes.contains(want),
            // `ServiceCollection` is an `IServiceCollection`.
            (Ty::Outside(have), Ty::Outside(want)) => last(have) == last(want) || last(want) == format!("I{}", last(have)),
            (Ty::Text(_), Ty::Outside(want)) => want == "builtins.str",
            (Ty::Each(_), Ty::Each(_)) | (Ty::Dict(..), Ty::Dict(..)) => true,
            _ => false,
        })
    }

    fn lookup(&self, env: &Env<'a>, name: &str, line: Line) -> Vec<Found> {
        // C++: the line says which namespaces the code is in.
        if self.n.world.files[env.file].lang == Lang::Cpp {
            return self.n.lookup_at(env.file, name, line);
        }
        match env.loading {
            true => self.n.lookup_at(env.file, name, line),
            false => self.n.lookup(env.file, name),
        }
    }

    /// Records the use of a name and gives its value.
    fn found(&mut self, found: Vec<Found>, role: Role, line: Line, env: &mut Env<'a>) -> Val {
        let mut out = Vec::new();
        for f in found {
            let alt = |ty| Alt { ty, likely: f.likely, why: f.steps.clone() };
            match f.target {
                Target::Symbol(s) => match self.n.symbols[s].kind {
                    Kind::Class => {
                        if role == Role::Use {
                            self.emit(env, s, LinkKind::Ref, line, f.likely, &f.steps);
                        }
                        out.push(alt(Ty::Class(s)));
                    }
                    Kind::Function | Kind::Method => {
                        if role != Role::Callee {
                            self.emit(env, s, LinkKind::Ref, line, f.likely, &f.steps);
                        }
                        out.push(alt(Ty::Function(s, None)));
                    }
                    Kind::Variable => {
                        self.emit(env, s, LinkKind::Ref, line, f.likely, &f.steps);
                        let mut val = self.variable(s);
                        for step in f.steps.iter().rev() {
                            val.iter_mut().for_each(|a| a.why.insert(0, step.clone()));
                        }
                        merge(&mut out, val);
                    }
                    // Settings and services are no names of the code.
                    Kind::Module | Kind::Table | Kind::Column | Kind::Setting | Kind::Service | Kind::Operation | Kind::Command | Kind::Package => {}
                },
                Target::File(file) => out.push(alt(Ty::Module(file))),
                Target::Dir(repo, ref path) => out.push(alt(Ty::Dir(repo, path.clone()))),
                Target::Outside(ref name) => out.push(alt(Ty::Outside(name.clone()))),
                Target::Space(ref space) => out.push(alt(Ty::Space(space.clone()))),
            }
        }
        out
    }

    /// Records the use of `value.name` and gives its value.
    fn attr(&mut self, base: Val, name: &str, line: Line, role: Role, env: &mut Env<'a>) -> Val {
        if base.iter().any(|a| matches!(a.ty, Ty::Settings(_))) {
            let (sections, rest): (Val, Val) = base.into_iter().partition(|a| matches!(a.ty, Ty::Settings(_)));
            let mut out = Vec::new();
            for alt in &sections {
                let Ty::Settings(prefix) = &alt.ty else { continue };
                merge(&mut out, self.section_attr(prefix, name, line, role, env));
            }
            if !rest.is_empty() {
                merge(&mut out, self.attr(rest, name, line, role, env));
            }
            return out;
        }
        let unknown = base.iter().all(|a| matches!(&a.ty, Ty::Text(t) if t.is_param())) && !is_text_method(name);
        if unknown && role == Role::Callee {
            self.unclear(env, line, name, "the type of the object is not known".into());
        }
        let mut out = Vec::new();
        let lang = self.n.world.files[env.file].lang;
        let sharp = lang.spec().extensions;
        for alt in base {
            // Kotlin: `Ship::class.java` is a Java `Class`, and `Class.kotlin` a `KClass`.
            if lang == Lang::Kotlin
                && let Ty::Outside(from) = &alt.ty
                && let Some(to) = crate::lang::kotlin::class_attr(from.rsplit('.').next().unwrap_or(from), name)
            {
                merge(&mut out, vec![add_why(Alt { ty: Ty::Outside(to.to_string()), likely: false, why: Vec::new() }, &alt)]);
                continue;
            }
            // Kotlin: an extension the file imports, as `okio.use`, comes before the standard one.
            if lang == Lang::Kotlin
                && crate::lang::kotlin::is_scope_function(name)
                && let Some(got) = self.extension(&alt, name, line, role, env)
            {
                merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                continue;
            }
            // Kotlin: `x.let { ... }` runs the lambda on `x`, unless its class has a `let` of its own.
            if lang == Lang::Kotlin
                && crate::lang::kotlin::is_scope_function(name)
                && !matches!(alt.ty, Ty::Space(_) | Ty::Module(_) | Ty::Dir(..))
                && !matches!(alt.ty, Ty::Object(c) | Ty::Class(c) if self.find_member(c, name).is_some())
            {
                let got = one(Ty::Method(Box::new(alt.ty.clone()), name.to_string()));
                merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                continue;
            }
            if sharp && let Some(got) = self.extension(&alt, name, line, role, env) {
                merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                continue;
            }
            if lang == Lang::Rust
                && role == Role::Callee
                && let Some(got) = self.trait_method(&alt, name, env)
            {
                merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                continue;
            }
            if lang == Lang::Ruby
                && let Ty::Class(class) = alt.ty
            {
                let got = self.ruby_class_attr(class, name, &alt, role, line, env);
                merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                continue;
            }
            // Ruby: `ship.class` is the class of the ship.
            if lang == Lang::Ruby
                && let Ty::Object(class) = alt.ty
                && name == "class"
            {
                merge(&mut out, vec![Alt { ty: Ty::Class(class), ..alt.clone() }]);
                continue;
            }
            // Ruby: a method written outside any class is one of every object.
            if lang == Lang::Ruby
                && let Ty::Object(class) = alt.ty
                && self.find_member(class, name).is_none()
                && let Some(got) = self.ruby_object_method(name, &alt, role, line, env)
            {
                merge(&mut out, got);
                continue;
            }
            // Ruby: a method that every object has, as `is_a?` or `raise`
            if lang == Lang::Ruby
                && let Ty::Object(class) = alt.ty
                && crate::lang::ruby::is_object_method(name)
                && self.find_member(class, name).is_none()
            {
                merge(&mut out, outside(&format!("builtins.Object.{name}")));
                continue;
            }
            let got = match &alt.ty {
                Ty::Space(space) => {
                    let mut found = self.n.space_attr(env.file, space, name);
                    with_why(&mut found, &alt);
                    self.found(found, role, line, env)
                }
                Ty::Module(file) => {
                    let mut found = self.n.lookup_exported(*file, name);
                    if found.is_empty() {
                        found = self.n.submodule(&Target::File(*file), name);
                    }
                    if found.is_empty() && gives_one_value(self.n.world.files[*file].lang) {
                        // `module.exports = ship`, then `require("./ship").sail`
                        let default = self.module_default(one(alt.ty.clone()), line, env);
                        let same = matches!(&default[..], [Alt { ty: Ty::Module(f), .. }] if f == file);
                        if !default.is_empty() && !same {
                            let got = self.attr(default, name, line, role, env);
                            merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                            continue;
                        }
                    }
                    with_why(&mut found, &alt);
                    self.found(found, role, line, env)
                }
                Ty::Dir(repo, dir) => {
                    let mut found = self.n.submodule(&Target::Dir(*repo, dir.clone()), name);
                    with_why(&mut found, &alt);
                    self.found(found, role, line, env)
                }
                Ty::Class(class) => {
                    let class = *class;
                    match self.find_member(class, name) {
                        Some(m) => self.use_members(m, class, &alt, role, line, env),
                        None if let Some(inner) = self.inner_control(class, name) => one(Ty::Class(inner)),
                        // Rust: `#[derive(Default)]` gives `Ship::default()`.
                        None if lang == Lang::Rust && name == "default" => {
                            self.emit(env, class, LinkKind::Ref, line, alt.likely, &alt.why);
                            one(Ty::Method(Box::new(Ty::Object(class)), crate::lang::rust::CALLED.into()))
                        }
                        None => {
                            self.emit(env, class, LinkKind::Ref, line, alt.likely, &alt.why);
                            self.use_field(class, name, &alt, line, env);
                            let val = self.find_attr(class, name);
                            if val.is_empty() && self.order(class).outside {
                                one(Ty::Result("a parent class".into()))
                            } else {
                                val
                            }
                        }
                    }
                }
                Ty::Object(class) if name == "__class__" => one(Ty::Class(*class)),
                Ty::Object(class) => {
                    let class = *class;
                    // Java and Kotlin: `ship.name` is the field, also when a method `name()` exists.
                    let member = match role != Role::Callee && lang.spec().fields_apart && self.field(class, name).is_some() {
                        true => None,
                        false => self.find_member(class, name),
                    };
                    // Java: `ship.getName()` reads the property `name` of a Kotlin class.
                    let property = match (member, role, lang) {
                        (None, Role::Callee, Lang::Java) if self.n.world.files[self.n.symbols[class].file].lang == Lang::Kotlin => {
                            crate::lang::kotlin::property_of(name).filter(|p| self.field(class, p).is_some())
                        }
                        _ => None,
                    };
                    match member {
                        Some(m) => self.use_members(m, class, &alt, role, line, env),
                        None if let Some(property) = property => {
                            let val = self.object_attr(class, &property, &alt, Role::Use, line, env);
                            let val = if val.is_empty() { outside("builtins.object") } else { val };
                            val.into_iter().map(|a| Alt { ty: Ty::Method(Box::new(a.ty), GETTER.into()), ..a }).collect()
                        }
                        None if let Some(inner) = self.inner_control(class, name) => one(Ty::Class(inner)),
                        None if lang == Lang::Rust
                            && role == Role::Callee
                            && let Some(got) = self.rust_method(class, name) =>
                        {
                            got
                        }
                        None => self.object_attr(class, name, &alt, role, line, env),
                    }
                }
                Ty::Super(class, object) => {
                    let order = self.order(*object);
                    // The other parts of a class are the class: what `super` names is a parent's.
                    let group: Vec<SymId> = std::iter::once(*class).chain(self.n.parts_of(*class).iter().copied()).collect();
                    let after = order.classes.iter().skip_while(|c| *c != class).skip(1).filter(|c| !group.contains(c));
                    let parent = after.clone().next().copied();
                    let member = after.copied().find_map(|c| self.n.member(c, name));
                    // `super.size` reads the field of a parent, in the languages that declare
                    // fields, and in Java, Kotlin and Dart also beside a method `size()`.
                    let spec = lang.spec();
                    let declared = spec.spaces || spec.java_types || spec.fields_apart;
                    let apart = role != Role::Callee && spec.fields_apart;
                    let field = parent.filter(|p| declared && (member.is_none() || apart) && self.field(*p, name).is_some());
                    match (member, field) {
                        (_, Some(p)) => {
                            self.use_field(p, name, &alt, line, env);
                            self.find_attr(p, name)
                        }
                        (Some(m), _) => self.use_member(m, *object, &alt, role, line, env),
                        // C# and Java: a parent with no constructor in the code has one that the
                        // compiler wrote, and calling it is a use of the class.
                        (None, None) if name == "constructor" && self.n.world.files[env.file].lang.spec().spaces => {
                            let parent = order.classes.iter().skip_while(|c| *c != class).nth(1).copied();
                            match parent {
                                Some(p) => one(Ty::Class(p)),
                                None => one(Ty::Outside("builtins.object".into())),
                            }
                        }
                        (None, None) => one(Ty::Outside("builtins.object".into())),
                    }
                }
                Ty::Each(_) | Ty::Dict(..) | Ty::Tuple(_) => {
                    one(Ty::Method(Box::new(alt.ty.clone()), name.to_string()))
                }
                Ty::Keyed(keys) => keys.iter().find(|(key, _)| key == name).map(|(_, held)| held.clone()).unwrap_or_default(),
                Ty::Outside(from) if from.starts_with("builtins.") => outside("builtins.object"),
                Ty::Outside(from) => outside(&format!("{from}.{name}")),
                Ty::Result(from) => {
                    if role == Role::Callee {
                        self.unclear(env, line, name, format!("the object comes from {from}, which was not read"));
                    }
                    one(Ty::Result(from.clone()))
                }
                Ty::Answer(from, flow) => {
                    if role == Role::Callee {
                        self.unclear(env, line, name, format!("the object comes from {from}, which was not read"));
                    }
                    self.answer_attr(from, flow, name, line, env)
                }
                Ty::Setter(_) => Vec::new(),
                // Read at the start, by `section_attr`
                Ty::Settings(_) => Vec::new(),
                Ty::Text(_) if is_text_method(name) => one(Ty::Method(Box::new(alt.ty.clone()), name.to_string())),
                Ty::Text(text) if text.is_param() => Vec::new(),
                Ty::Client(class, _) => match sends(class, name) {
                    true => one(Ty::Method(Box::new(alt.ty.clone()), name.to_string())),
                    false => outside(&format!("{class}.{name}")),
                },
                Ty::Router(site, is_app) => {
                    let flask = self.flask_seen.contains(site);
                    match is_route_maker(name) || flask && *is_app && name == "test_client" {
                        true => one(Ty::Method(Box::new(alt.ty.clone()), name.to_string())),
                        false if flask => outside(&format!("flask.{}.{name}", if *is_app { "Flask" } else { "Blueprint" })),
                        false => outside(&format!("fastapi.{}.{name}", if *is_app { "FastAPI" } else { "APIRouter" })),
                    }
                }
                Ty::Function(..) | Ty::Method(..) | Ty::Text(_) => outside("builtins.object"),
            };
            let got = match alt.ty {
                Ty::Object(class) | Ty::Class(class) => self.named_texts(got, class, name, env),
                _ => got,
            };
            merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
        }
        out
    }

    /// A JavaScript or Lua module used as a value means what it exports as `default`, which can be
    /// another module that exports its own.
    fn module_default(&mut self, val: Val, line: Line, env: &mut Env<'a>) -> Val {
        let mut out = Vec::new();
        for alt in val {
            let mut alt = alt;
            let mut seen = Vec::new();
            while let Ty::Module(file) = alt.ty {
                if !gives_one_value(self.n.world.files[file].lang) || seen.contains(&file) {
                    break;
                }
                seen.push(file);
                let mut found = self.n.lookup_exported(file, "default");
                found.retain(|f| f.target != Target::File(file));
                if found.is_empty() {
                    break;
                }
                with_why(&mut found, &alt);
                let emit = std::mem::replace(&mut env.emit, false);
                let got = self.found(found, Role::Callee, line, env);
                env.emit = emit;
                match &got[..] {
                    [one @ Alt { ty: Ty::Module(_), .. }] => alt = one.clone(),
                    _ => {
                        merge(&mut out, got);
                        alt = Alt { ty: Ty::Result(String::new()), likely: false, why: Vec::new() };
                        break;
                    }
                }
            }
            if !matches!(&alt.ty, Ty::Result(n) if n.is_empty()) {
                out.push(alt);
            }
        }
        out
    }

    fn use_member(&mut self, member: SymId, object: SymId, alt: &Alt, role: Role, line: Line, env: &mut Env<'a>) -> Val {
        let symbol = &self.n.symbols[member];
        if symbol.kind == Kind::Class {
            if role == Role::Use {
                self.emit(env, member, LinkKind::Ref, line, alt.likely, &alt.why);
            }
            return one(Ty::Class(member));
        }
        let on_object = matches!(alt.ty, Ty::Object(_) | Ty::Super(..));
        let property = symbol.defs.iter().any(|d| matches!(d, Def::Function(f) if is_property(f)));
        if property && on_object {
            self.emit(env, member, LinkKind::Ref, line, alt.likely, &alt.why);
            return self.returned(member, Some(object));
        }
        if role != Role::Callee {
            self.emit(env, member, LinkKind::Ref, line, alt.likely, &alt.why);
        }
        one(Ty::Function(member, Some(object)))
    }

    /// An attribute that is no method of the class itself
    fn object_attr(&mut self, class: SymId, name: &str, alt: &Alt, role: Role, line: Line, env: &mut Env<'a>) -> Val {
        self.use_field(class, name, alt, line, env);
        let val = self.find_attr(class, name);
        if !val.is_empty() {
            return val;
        }
        if self.has_attr(class, name) {
            if role == Role::Callee {
                self.unclear(env, line, name, "the type of the object is not known".into());
            }
            return Vec::new();
        }
        // A class made to be mixed into others uses what those others have. Not in C#, Java or
        // Dart, where the compiler takes the method of the class itself or of its parents, as
        // `toString` of `Object`.
        let mut out = Vec::new();
        let mut members: Vec<SymId> = Vec::new();
        let spec = self.n.world.files[env.file].lang.spec();
        let typed = spec.spaces || spec.typed;
        for child in self.children.get(&class).cloned().unwrap_or_default().into_iter().filter(|_| !typed) {
            match self.find_member(child, name) {
                Some(m) if members.contains(&m) => {}
                Some(m) => {
                    members.push(m);
                    let place = &self.n.symbols[child];
                    let mut mixed = alt.clone();
                    mixed.likely = true;
                    mixed.why.push(Step { file: place.file, line: place.line, what: "mixed in here" });
                    merge(&mut out, self.use_member(m, child, &mixed, role, line, env));
                }
                None => merge(&mut out, self.find_attr(child, name)),
            }
        }
        if out.is_empty() {
            if self.order(class).outside {
                return self.attr(one(Ty::Result("a parent class".into())), name, line, role, env);
            }
            if role == Role::Callee {
                self.unclear(env, line, name, "the class has no such method".into());
            }
        }
        out
    }

    // ---------- calls ----------

    fn call(&mut self, e: &'a Expr, function: &'a Expr, args: &'a [Arg], env: &mut Env<'a>) -> Val {
        if let (ExprKind::Name(name), Some(class)) = (&function.kind, env.class)
            && name == "super"
        {
            return one(Ty::Super(class, env.object.unwrap_or(class)));
        }
        let plain = matches!(function.kind, ExprKind::Name(_));
        let counted = self.n.world.files[env.file].lang.spec().counted_calls;
        let calling = std::mem::replace(&mut env.calling, (counted && plain).then_some(args.len()));
        let callee = self.expr(function, Role::Callee, env);
        env.calling = calling;
        let callee = self.module_default(callee, function.line, env);
        let settings = self.n.world.files[env.file].lang.spec().settings;
        let read = match args.first() {
            Some(Arg { name: None, value: Expr { kind: ExprKind::Text(key), .. }, .. }) => {
                self.read_by_name(function, &callee, settings, key, e.line, env)
            }
            Some(Arg { name: None, value: Expr { kind: ExprKind::Name(param), .. }, .. }) => {
                self.read_by_param(function, &callee, settings, param, e.line, env);
                None
            }
            _ => None,
        };
        let callee = match (&function.kind, self.n.world.files[env.file].lang) {
            (ExprKind::Name(_), Lang::Kotlin) => self.by_receiver(callee, env),
            _ => callee,
        };
        // Ruby: `bolt.send(:slide, 2)` is `bolt.slide(2)`.
        let (callee, args) = match self.sent_by_name(e, function, &callee, args, env) {
            Some(method) => (method, &args[1..]),
            None => (callee, args),
        };
        let sharp = self.n.world.files[env.file].lang.spec().spaces;
        let rust = self.n.world.files[env.file].lang == Lang::Rust;
        let own = self.n.world.files[env.file].lang.spec().passes_items;
        let mut given: Vec<Val> = Vec::new();
        let answer = on_answer(&callee);
        for (i, a) in args.iter().enumerate() {
            // A method of the answer of a web call gives the answer, or a thing of it, to its function.
            if answer && matches!(a.value.kind, ExprKind::Func(_)) {
                env.lambda = if i == 0 { answer_params(&callee) } else { Vec::new() };
            } else if (sharp || rust || own.is_some()) && matches!(a.value.kind, ExprKind::Func(_)) {
                let through = matches!(function.kind, ExprKind::Attr(..));
                let kotlin = self.n.world.files[env.file].lang == Lang::Kotlin;
                env.lambda = self.lambda_params(&callee, i, a, through, kotlin, own);
                if self.n.world.files[env.file].lang == Lang::Kotlin {
                    env.receiver = self.lambda_receiver(function, &callee, i, a, through, &given);
                }
            }
            // Ruby: the block of `Class.new(Ship) do ... end` is the code of a new kind of ship.
            let parent = match (&function.kind, &a.value.kind, given.first()) {
                (ExprKind::Attr(class, new), ExprKind::Func(_), Some(first))
                    if new == "new"
                        && matches!(&class.kind, ExprKind::Name(c) if c == "Class" || c == "::Class")
                        && self.n.world.files[env.file].lang == Lang::Ruby =>
                {
                    first.iter().find_map(|a| if let Ty::Class(p) = a.ty { Some(p) } else { None })
                }
                _ => None,
            };
            let class_body = env.class_body;
            if parent.is_some() {
                env.class_body = parent;
            }
            given.push(self.expr(&a.value, Role::Use, env));
            env.class_body = class_body;
            env.lambda.clear();
            env.receiver = None;
        }
        if let ExprKind::Attr(container, method) = &function.kind
            && matches!(method.as_str(), "append" | "add" | "appendleft" | "push" | "push_back" | "push_front")
            && let Some(item) = given.first()
        {
            self.add_to(container, Vec::new(), item.clone(), env);
        }
        self.named_in_text(function, &callee, args, &given, env);
        self.posted(e, function, args, &given, env);
        if let Some(found) = self.hidden(e, function, &callee, args, &given, env) {
            return found;
        }

        // Ruby: `Class.new(Ship)` makes a new kind of ship.
        if let ExprKind::Attr(class, new) = &function.kind
            && new == "new"
            && matches!(&class.kind, ExprKind::Name(c) if c == "Class" || c == "::Class")
            && self.n.world.files[env.file].lang == Lang::Ruby
            && let Some(first) = given.first()
        {
            let parents: Val = first.iter().filter(|a| matches!(a.ty, Ty::Class(_))).cloned().collect();
            if !parents.is_empty() {
                return parents;
            }
        }
        let known = callee.iter().filter(|a| matches!(a.ty, Ty::Function(..) | Ty::Class(_) | Ty::Object(_))).count();
        let mut out = Vec::new();
        for alt in &callee {
            let likely = alt.likely || known > 1;
            let got = match &alt.ty {
                Ty::Function(f, object) => {
                    let typed = self.n.world.files[env.file].lang.spec().spaces;
                    // C# and Java: no overload of the class takes that many arguments, so the
                    // method is one of a parent's, maybe from outside the code.
                    let f = &match typed {
                        true => match self.overload(*f, *object, args.len()) {
                            Some(m) => m,
                            None => continue,
                        },
                        false => *f,
                    };
                    self.emit(env, *f, LinkKind::Call, e.line, likely, &alt.why);
                    self.pass(*f, object.is_some(), args, &given, env);
                    let call = Passing { function: *f, object: *object, line: e.line, args, given: &given };
                    self.sent_inside(&call, alt, env);
                    // The object of a method, and the receiver of a Kotlin extension
                    let n = self.n;
                    let extension = || {
                        n.world.files[env.file].lang == Lang::Kotlin
                            && n.symbols[*f].defs.iter().any(|d| matches!(d, Def::Function(d) if has_decorator(d, "extension")))
                    };
                    let object = object.filter(|_| n.symbols[*f].kind == Kind::Method || extension());
                    // Rust: a function that gives what its caller gives it
                    if rust
                        && let Some(Def::Function(d)) = n.symbols[*f].defs.first()
                        && let Some(returns) = &d.returns
                        && mentions_given(returns)
                    {
                        self.given_back(returns, &given)
                    } else {
                        let val = self.returned_for(*f, object, typed.then_some(args.len()));
                        self.with_passed(val, &call, env)
                    }
                }
                Ty::Class(c) => {
                    let alt = Alt { likely, ..alt.clone() };
                    if let Some(init) = self.made(*c, &alt, e.line, env) {
                        self.pass(init, true, args, &given, env);
                        let call = Passing { function: init, object: Some(*c), line: e.line, args, given: &given };
                        self.sent_inside(&call, &alt, env);
                    }
                    let step = self.step(env, e.line, "created here");
                    let mut made = because(one(Ty::Object(*c)), step, false);
                    // A router of FastAPI made from a class of the code. Its own methods stay its own.
                    if let Some((is_app, flask)) = self.router_class(*c) {
                        merge(&mut made, self.new_router(is_app, flask, e.line, args, &given, env));
                    }
                    made
                }
                Ty::Object(c) => match self.find_member(*c, "__call__") {
                    Some(m) => {
                        self.emit(env, m, LinkKind::Call, e.line, likely, &alt.why);
                        self.returned(m, Some(*c))
                    }
                    None => Vec::new(),
                },
                Ty::Method(container, name) => match &**container {
                    Ty::Settings(prefix) => self.section_call(prefix, name, args, e.line, env),
                    // The getter of a Kotlin property gives its value.
                    container if name == GETTER => one(container.clone()),
                    Ty::Text(text) => self.text_call(text, name, args, &given, env),
                    Ty::Client(class, base) => {
                        // Flask: a test that names another host, as `client.get("/", base_url="http://b.test")`,
                        // may not reach the route.
                        let other_host = class == FLASK_CLIENT
                            && (args.iter().filter(|a| a.name.is_none()).count() > 1 || args.iter().any(|a| matches!(a.name.as_deref(), Some("base_url" | "subdomain"))));
                        if !other_host {
                            self.web_call(Some((class, base)), name, e.line, args, &given, env);
                        }
                        self.response(&format!("{class}.{name}"), e.line, env)
                    }
                    Ty::Answer(from, flow) => self.answer_call(from, flow, Some(name), args, &given, e.line, env),
                    // Flask: the test client of an app sends its calls to the app itself.
                    Ty::Router(site, true) if name == "test_client" => one(Ty::Client(FLASK_CLIENT.into(), Text(vec![Piece::App(*site)]))),
                    Ty::Router(site, is_app) => {
                        self.router_call(*site, name, e.line, args, &given, env);
                        match self.flask_seen.contains(site) {
                            true => one(Ty::Result(format!("flask.{}.{name}", if *is_app { "Flask" } else { "Blueprint" }))),
                            false => one(Ty::Result(format!("fastapi.{name}"))),
                        }
                    }
                    // Rust: `.map(|m| m.start())` gives what the closure gives back.
                    container if rust && crate::lang::rust::maps(name) && let Some(back) = closure_gives(&given) => match container {
                        Ty::Each(_) if !matches!(name.as_ref(), "map_or" | "map_or_else" | "unwrap_or_else" | "or_else") => each(back),
                        _ => back,
                    },
                    container if let Some(own) = self.n.world.files[env.file].lang.spec().methods => {
                        own(container, name).unwrap_or_else(|| method(container, name, &given))
                    }
                    _ => method(container, name, &given),
                },
                Ty::Outside(name) => match self.made_for_web(name, e.line, args, &given, env) {
                    Some(val) => val,
                    None => self.outside_call(name, args, &given, env),
                },
                Ty::Result(name) => one(Ty::Result(name.clone())),
                Ty::Answer(from, flow) => match flow.path.split_last() {
                    Some((Hop::Field(method), before)) => {
                        let of = Flow { source: flow.source.clone(), whole: false, path: before.to_vec() };
                        self.answer_call(from, &of, Some(method), args, &given, e.line, env)
                    }
                    Some((Hop::Item, _)) => one(Ty::Result(from.clone())),
                    None => self.answer_call(from, flow, None, args, &given, e.line, env),
                },
                Ty::Setter(site) => {
                    self.keep(*site, args.first(), given.first().unwrap_or(&Vec::new()), e.line, env);
                    Vec::new()
                }
                _ => Vec::new(),
            };
            merge(&mut out, got.into_iter().map(|a| add_why(a, alt)).collect());
        }
        // hey-api writes the code of its client too. In its own files, this makes the client of the contract.
        if let ExprKind::Name(name) = &function.kind
            && matches!(name.as_str(), "createClient" | "createConfig")
            && self.n.world.files[env.file].module.made_by == Some(HEY_API)
        {
            merge(&mut out, self.made_client(HEY_API, args, &given, &["baseUrl", "baseURL"], env));
        }
        match read {
            Some(read) if out.is_empty() => read,
            _ => out,
        }
    }

    /// Rust: what a function gives back that its caller gives it, as the result of the closure
    /// that `timed(|| parse(text))` passes
    fn given_back(&self, returns: &Expr, given: &[Val]) -> Val {
        let at = |name: &str| name.strip_prefix(crate::lang::rust::GIVEN).and_then(|i| i.parse::<usize>().ok()).and_then(|i| given.get(i));
        match &returns.kind {
            ExprKind::Name(n) => at(n).cloned().unwrap_or_default(),
            ExprKind::Call(f, args) if args.is_empty() => match &f.kind {
                ExprKind::Name(n) => at(n)
                    .map(|v| {
                        v.iter()
                            .filter_map(|a| match &a.ty {
                                Ty::Method(inner, name) if name == crate::lang::rust::CALLED => Some(Alt { ty: (**inner).clone(), ..a.clone() }),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => Vec::new(),
            },
            ExprKind::Tuple(items) => one(Ty::Tuple(items.iter().map(|i| self.given_back(i, given)).collect())),
            ExprKind::Index(base, items) if matches!(&base.kind, ExprKind::Name(n) if n == "tuple") => {
                one(Ty::Tuple(items.iter().map(|i| self.given_back(i, given)).collect()))
            }
            ExprKind::Index(base, items) if matches!(&base.kind, ExprKind::Name(n) if n == "Vec") => {
                each(items.first().map(|i| self.given_back(i, given)).unwrap_or_default())
            }
            _ => Vec::new(),
        }
    }

    /// Remembers what a call gives to parameters that have no type hint.
    fn pass(&mut self, function: SymId, on_object: bool, args: &[Arg], given: &[Val], env: &Env<'a>) {
        let n = self.n;
        let symbol = &n.symbols[function];
        let is_test = |file: FileId| n.world.files[file].is_test;
        // What a test gives to real code is often a fake.
        if !env.emit || (is_test(env.file) && !is_test(symbol.file)) {
            return;
        }
        let Some(Def::Function(f)) = symbol.defs.last() else { return };
        let skip = usize::from(on_object && symbol.kind == Kind::Method && !has_decorator(f, "staticmethod"));
        for (param, i) in given_to(f, skip, args) {
            // A hint such as `FastAPI` does not say which app it is.
            let exact = given[i].iter().any(|a| matches!(a.ty, Ty::Router(..)));
            if (param.hint.is_none() || exact) && informative(&given[i]) && depth(&given[i]) < 4 {
                let step = self.step(env, args[i].value.line, "passed here");
                let val = because(given[i].clone(), step, true);
                merge(self.passing.entry((function, param.name.clone())).or_default(), val);
            }
        }
    }

    fn outside_call(&mut self, name: &str, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Val {
        let first = given.first().cloned().unwrap_or_default();
        let last = name.rsplit('.').next().unwrap_or(name);
        if let Some(builtin) = name.strip_prefix("builtins.") {
            return match builtin {
                "list" | "set" | "frozenset" | "tuple" | "sorted" | "reversed" | "iter" | "filter" | "aiter" => {
                    each(items(given.last().unwrap_or(&first)))
                }
                "enumerate" => each(one(Ty::Tuple(vec![outside("builtins.int"), items(&first)]))),
                // Go: `append(items, x)` is the list, and a loop over a value gets pairs: the key
                // and value of a map, the place and item of anything else.
                "append" => first,
                "range!" => each(
                    first
                        .iter()
                        .map(|a| {
                            let pair = match &a.ty {
                                Ty::Dict(keys, values) => vec![keys.clone(), values.clone()],
                                _ => vec![outside("builtins.int"), items(&vec![a.clone()])],
                            };
                            Alt { ty: Ty::Tuple(pair), ..a.clone() }
                        })
                        .collect(),
                ),
                "zip" => each(one(Ty::Tuple(given.iter().map(items).collect()))),
                "next" | "anext" => items(&first),
                "max" | "min" if given.len() == 1 => items(&first),
                "dict" if given.is_empty() => one(Ty::Dict(Vec::new(), Vec::new())),
                "dict" => first,
                "type" => first
                    .into_iter()
                    .filter_map(|a| match a.ty {
                        Ty::Object(c) => Some(Alt { ty: Ty::Class(c), ..a }),
                        _ => None,
                    })
                    .collect(),
                "getattr" => match args.get(1).map(|a| &a.value.kind) {
                    Some(ExprKind::Text(attr)) => self.attr(first, attr, args[1].value.line, Role::Use, env),
                    Some(_) if let Some(attr) = self.constant_text(&args[1].value, env) => self.attr(first, &attr, args[1].value.line, Role::Use, env),
                    // `getattr(locks, name)` can be any name of the module or the class.
                    Some(_) if first.iter().any(|a| matches!(a.ty, Ty::Module(_) | Ty::Class(_) | Ty::Object(_))) => {
                        self.later(env, args[1].value.line, "getattr", hidden::MEMBER_LATER);
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                _ => outside("builtins.object"),
            };
        }
        match last {
            "Depends" | "Security" => {
                let mut out = Vec::new();
                for alt in first {
                    let got = match alt.ty {
                        Ty::Function(f, _) => self.unwrapped(f),
                        Ty::Class(c) => one(Ty::Object(c)),
                        Ty::Object(c) => match self.find_member(c, "__call__") {
                            Some(m) => self.returned(m, Some(c)),
                            None => Vec::new(),
                        },
                        _ => Vec::new(),
                    };
                    merge(&mut out, got.into_iter().map(|a| add_why(a, &alt)).collect());
                }
                out
            }
            "cast" if name == "typing.cast" => {
                args.first().map(|a| self.hint(&a.value, env)).unwrap_or_default()
            }
            "gather" if name == "asyncio.gather" => one(Ty::Tuple(given.to_vec())),
            "run" | "wait_for" | "shield" | "create_task" | "ensure_future" if name.starts_with("asyncio.") => first,
            "copy" | "deepcopy" if name.starts_with("copy.") => first,
            "replace" if name == "dataclasses.replace" => first,
            // Flask: the answer of a route is what `jsonify` gets.
            "jsonify" if name == "flask.jsonify" || name == "flask.json.jsonify" => first,
            "partial" if name == "functools.partial" => first,
            "defaultdict" | "OrderedDict" => {
                let made = first.iter().flat_map(|a| match &a.ty {
                    Ty::Class(c) => one(Ty::Object(*c)),
                    Ty::Outside(n) if n == "builtins.list" || n == "builtins.set" => one(Ty::Each(Vec::new())),
                    Ty::Outside(n) if n == "builtins.dict" => one(Ty::Dict(Vec::new(), Vec::new())),
                    _ => Vec::new(),
                });
                one(Ty::Dict(Vec::new(), made.collect()))
            }
            "deque" => each(items(&first)),
            // A class by its name: the result is an object of it, so never one of ours.
            _ if last.starts_with(|c: char| c.is_uppercase()) => outside(name),
            _ => one(Ty::Result(name.to_string())),
        }
    }

    /// `patch("app.ships.sail")` and `patch.object(ships, "sail")` name a symbol in text.
    fn named_in_text(&mut self, function: &Expr, callee: &Val, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) {
        if !matches!(last_name(function), Some("patch" | "setattr" | "object" | "spy" | "delattr"))
            || callee.iter().any(|a| matches!(a.ty, Ty::Function(..) | Ty::Class(_)))
        {
            return;
        }
        let text = |i: usize| match args.get(i).map(|a| &a.value) {
            Some(Expr { kind: ExprKind::Text(t), line }) => Some((t, *line)),
            _ => None,
        };
        if let Some((dotted, line)) = text(0) {
            for f in self.n.dotted(env.file, dotted) {
                if let Target::Symbol(s) = f.target {
                    self.emit(env, s, LinkKind::Ref, line, f.likely, &f.steps);
                }
            }
        } else if let (Some((name, line)), Some(base)) = (text(1), given.first()) {
            self.attr(base.clone(), name, line, Role::Use, env);
        }
    }

    // ---------- type hints ----------

    /// What a name or `a.b` in a type hint points to, without recording anything
    fn place(&mut self, e: &Expr, env: &Env<'a>) -> Vec<Found> {
        match &e.kind {
            ExprKind::Name(name) if self.n.world.files[env.file].lang == Lang::Ruby && crate::lang::ruby::is_constant(name) => {
                self.ruby_const(env, name)
            }
            ExprKind::Name(name) => {
                let sharp = self.n.world.files[env.file].lang.spec().spaces;
                let symbols = &self.n.symbols;
                for layer in env.layers.iter().rev() {
                    match layer.slots.get(name) {
                        // C# and Java: a name in a type is a class, as one declared in a function
                        Some(Slot::Bound(found))
                            if sharp && !found.iter().any(|f| matches!(f.target, Target::Symbol(s) if symbols[s].kind == Kind::Class)) => {}
                        Some(Slot::Bound(found)) => return found.clone(),
                        Some(Slot::Value(_)) if sharp => {}
                        Some(Slot::Value(_)) => return Vec::new(),
                        None => {}
                    }
                }
                // The classes inside the class, and in C# and Java those of the classes around it
                let mut around = env.class_body.or(env.class);
                while let Some(c) = around {
                    if let Some(member) = self.n.member(c, name)
                        && self.n.symbols[member].kind == Kind::Class
                    {
                        return vec![Found { target: Target::Symbol(member), likely: false, steps: Vec::new() }];
                    }
                    around = self.n.symbols[c].parent.filter(|p| sharp && self.n.symbols[*p].kind == Kind::Class);
                }
                let found = self.lookup(env, name, e.line);
                if found.is_empty() && self.n.is_builtin(env.file, name) {
                    let target = Target::Outside(format!("builtins.{name}"));
                    return vec![Found { target, likely: false, steps: Vec::new() }];
                }
                if found.is_empty() && sharp {
                    let target = Target::Outside(plain_name(name).to_string());
                    return vec![Found { target, likely: false, steps: Vec::new() }];
                }
                found
            }
            ExprKind::Attr(base, name) => {
                let mut out = Vec::new();
                for base in self.place(base, env) {
                    let mut found = match &base.target {
                        Target::File(f) => {
                            let found = self.n.lookup(*f, name);
                            if found.is_empty() { self.n.submodule(&base.target, name) } else { found }
                        }
                        Target::Dir(..) => self.n.submodule(&base.target, name),
                        Target::Space(space) => self.n.space_attr(env.file, space, name),
                        Target::Symbol(s) => {
                            let member = self.n.member(*s, name);
                            member
                                .map(|m| Found { target: Target::Symbol(m), likely: false, steps: Vec::new() })
                                .into_iter()
                                .collect()
                        }
                        Target::Outside(o) => {
                            let target = Target::Outside(format!("{o}.{name}"));
                            vec![Found { target, likely: false, steps: Vec::new() }]
                        }
                    };
                    for f in &mut found {
                        f.likely |= base.likely;
                        f.steps.splice(0..0, base.steps.iter().cloned());
                    }
                    out.extend(found);
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// The value that a type hint describes
    fn hint(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Val {
        use ExprKind::*;
        let sharp = self.n.world.files[env.file].lang == Lang::CSharp;
        let java = self.n.world.files[env.file].lang.spec().java_types;
        let php = self.n.world.files[env.file].lang == Lang::Php;
        match &e.kind {
            // Rust: what the caller gives, which a call works out
            Name(n) if n.starts_with(crate::lang::rust::GIVEN) => Vec::new(),
            Index(..) if !std::ptr::eq(crate::lang::rust::unbound(e), e) => self.hint(crate::lang::rust::unbound(e), env),
            Call(..) if mentions_given(e) => Vec::new(),
            Name(_) | Attr(..) => {
                let mut out = Vec::new();
                let mut places = self.place(e, env);
                // Java and Kotlin: a type is never a function, as `fun String(...)`. An import of
                // a function that makes ships, as `import a.internal.Ship`, leaves the type `Ship`
                // of this package.
                let symbols = &self.n.symbols;
                let is_function = |f: &Found| matches!(f.target, Target::Symbol(s) if matches!(symbols[s].kind, Kind::Function | Kind::Method));
                if java && places.iter().any(is_function) {
                    let name = last_name(e).unwrap_or_default();
                    places.retain(|f| !is_function(f));
                    if places.is_empty() && matches!(e.kind, Name(_)) {
                        places = self.n.lookup_class(env.file, name);
                    }
                    if places.is_empty() {
                        places.push(Found { target: Target::Outside(name.to_string()), likely: false, steps: Vec::new() });
                    }
                }
                for f in places {
                    let got = match &f.target {
                        Target::Symbol(s) => match self.n.symbols[*s].kind {
                            Kind::Class => one(Ty::Object(*s)),
                            Kind::Variable => self.alias(*s),
                            _ => Vec::new(),
                        },
                        Target::Outside(name) => match name.rsplit('.').next().unwrap_or("") {
                            // Java
                            "String" | "CharSequence" if java => outside("builtins.str"),
                            "Object" | "Any" if java => Vec::new(),
                            n if java && crate::lang::java::is_collection(n) => one(Ty::Each(Vec::new())),
                            n if java && crate::lang::java::is_map(n) => one(Ty::Dict(Vec::new(), Vec::new())),
                            n if java => outside(n),
                            // PHP
                            "string" if php => outside("builtins.str"),
                            "array" if php => one(Ty::Each(Vec::new())),
                            n if php => outside(n),
                            "Self" => env.object.map(|c| one(Ty::Object(c))).unwrap_or_default(),
                            "Any" | "object" | "Optional" | "Union" => Vec::new(),
                            "list" | "List" | "set" | "Set" | "Sequence" | "Iterable" | "Iterator" | "tuple" => {
                                one(Ty::Each(Vec::new()))
                            }
                            "dict" | "Dict" | "Mapping" => one(Ty::Dict(Vec::new(), Vec::new())),
                            // TypeScript
                            "any" | "unknown" | "never" | "void" | "undefined" => Vec::new(),
                            "Array" | "ReadonlyArray" => one(Ty::Each(Vec::new())),
                            "string" => outside("builtins.str"),
                            // C#
                            "String" if sharp => outside("builtins.str"),
                            "dynamic" if sharp => Vec::new(),
                            n if sharp && crate::lang::csharp::is_collection(n) => one(Ty::Each(Vec::new())),
                            _ => outside(name),
                        },
                        _ => Vec::new(),
                    };
                    let from = Alt { ty: Ty::Outside(String::new()), likely: f.likely, why: f.steps.clone() };
                    merge(&mut out, got.into_iter().map(|a| add_why(a, &from)).collect());
                }
                out
            }
            Binary(_, left, right) => {
                let mut val = self.hint(left, env);
                merge(&mut val, self.hint(right, env));
                val
            }
            Index(base, keys) => self.generic(base, keys, env),
            _ => Vec::new(),
        }
    }

    fn generic(&mut self, base: &'a Expr, keys: &'a [Expr], env: &mut Env<'a>) -> Val {
        let sharp = self.n.world.files[env.file].lang == Lang::CSharp;
        let go = self.n.world.files[env.file].lang == Lang::Go;
        let pb = self.n.world.files[env.file].lang == Lang::PowerBuilder;
        let java = self.n.world.files[env.file].lang.spec().java_types;
        let php = self.n.world.files[env.file].lang == Lang::Php;
        let rust = self.n.world.files[env.file].lang == Lang::Rust;
        let mut out = Vec::new();
        for f in self.place(base, env) {
            let got = match &f.target {
                Target::Symbol(s) if self.n.symbols[*s].kind == Kind::Class => one(Ty::Object(*s)),
                Target::Outside(name) => match name.rsplit('.').next().unwrap_or("") {
                    // Go: the types that its reader writes. PowerBuilder writes an array as Go does.
                    "[]" if pb => each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default()),
                    "[]" | "chan" if go => each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default()),
                    "map" if go => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "tuple" if go => one(Ty::Tuple(keys.iter().map(|k| self.hint(k, env)).collect())),
                    n if go => outside(n),
                    // Kotlin: `mutableListOf<Ship>()` and `mapOf<String, Ship>()`
                    n if java && crate::lang::kotlin::makes(n) == Some(false) => each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default()),
                    n if java && crate::lang::kotlin::makes(n) == Some(true) => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    // Java
                    n if java && crate::lang::java::is_collection(n) => {
                        each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default())
                    }
                    n if java && crate::lang::java::is_map(n) => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "Array" if java => each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default()),
                    n if java => outside(n),
                    // PHP: `array<int, Ship>` and `Ship[]`
                    "array" if php => each(keys.last().map(|k| self.hint(k, env)).unwrap_or_default()),
                    n if php => outside(n),
                    // Rust: what its reader writes for a list and a map
                    "Vec" if rust => each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default()),
                    "HashMap" if rust => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "Optional" | "ClassVar" | "Final" | "Required" | "NotRequired" | "Mapped" | "ReadOnly" => {
                        keys.first().map(|k| self.hint(k, env)).unwrap_or_default()
                    }
                    "Annotated" => {
                        let mut val = keys.first().map(|k| self.hint(k, env)).unwrap_or_default();
                        for extra in keys.iter().skip(1) {
                            if !informative(&val) {
                                val = better(val, self.quiet(extra, Role::Use, env));
                            }
                        }
                        val
                    }
                    "Union" => {
                        let mut val = Vec::new();
                        for k in keys {
                            merge(&mut val, self.hint(k, env));
                        }
                        val
                    }
                    "Awaitable" => keys.first().map(|k| self.hint(k, env)).unwrap_or_default(),
                    // TypeScript
                    "Promise" | "PromiseLike" | "Partial" | "Readonly" | "NonNullable" | "Observable" => {
                        keys.first().map(|k| self.hint(k, env)).unwrap_or_default()
                    }
                    "Array" | "ReadonlyArray" | "ReadonlySet" => {
                        each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default())
                    }
                    "Map" | "ReadonlyMap" | "Record" => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "Coroutine" => keys.last().map(|k| self.hint(k, env)).unwrap_or_default(),
                    // C#
                    "Task" | "ValueTask" | "Nullable" | "Lazy" | "ActionResult" | "Ok" | "IAsyncResult" if sharp => {
                        keys.first().map(|k| self.hint(k, env)).unwrap_or_default()
                    }
                    n if sharp && crate::lang::csharp::is_collection(n) => {
                        each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default())
                    }
                    "Dictionary" | "IDictionary" | "IReadOnlyDictionary" | "ConcurrentDictionary" | "SortedDictionary"
                    | "ImmutableDictionary" | "SortedList" | "ILookup"
                        if sharp =>
                    {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "tuple" | "Tuple" if !matches!(keys.last(), Some(Expr { kind: ExprKind::Plain, .. })) => {
                        one(Ty::Tuple(keys.iter().map(|k| self.hint(k, env)).collect()))
                    }
                    "list" | "List" | "set" | "Set" | "frozenset" | "FrozenSet" | "Sequence" | "Iterable" | "Iterator"
                    | "Collection" | "AsyncIterator" | "AsyncIterable" | "Generator" | "AsyncGenerator" | "deque"
                    | "Deque" | "tuple" | "Tuple" | "MutableSequence" | "AbstractSet" | crate::lang::c::ARRAY => {
                        each(keys.first().map(|k| self.hint(k, env)).unwrap_or_default())
                    }
                    "dict" | "Dict" | "Mapping" | "MutableMapping" | "defaultdict" | "DefaultDict" | "OrderedDict" => {
                        let mut vals = keys.iter().map(|k| self.hint(k, env));
                        one(Ty::Dict(vals.next().unwrap_or_default(), vals.next().unwrap_or_default()))
                    }
                    "type" | "Type" => {
                        let val = keys.first().map(|k| self.hint(k, env)).unwrap_or_default();
                        val.into_iter()
                            .filter_map(|a| match a.ty {
                                Ty::Object(c) => Some(Alt { ty: Ty::Class(c), ..a }),
                                _ => None,
                            })
                            .collect()
                    }
                    "Literal" => outside("builtins.str"),
                    _ => outside(name),
                },
                _ => Vec::new(),
            };
            let from = Alt { ty: Ty::Outside(String::new()), likely: f.likely, why: f.steps.clone() };
            merge(&mut out, got.into_iter().map(|a| add_why(a, &from)).collect());
        }
        out
    }

    /// `Service = Annotated[ShipService, Depends(...)]` used as a type hint
    fn alias(&mut self, variable: SymId) -> Val {
        if !self.aliases.insert(variable) {
            return Vec::new();
        }
        let n = self.n;
        let symbol = &n.symbols[variable];
        let mut env = self.env(symbol.file, variable);
        let mut out = Vec::new();
        for def in &symbol.defs {
            let Def::Value { value: Some(value), .. } = def else { continue };
            let val = match &value.kind {
                ExprKind::Call(f, args) => match last_name(f) {
                    Some("NewType") => args.get(1).map(|a| self.hint(&a.value, &mut env)).unwrap_or_default(),
                    Some("TypeVar") => {
                        let bound = args.iter().find(|a| a.name.as_deref() == Some("bound"));
                        bound.map(|a| self.hint(&a.value, &mut env)).unwrap_or_default()
                    }
                    _ => Vec::new(),
                },
                _ => self.hint(value, &mut env),
            };
            let step = Step { file: symbol.file, line: symbol.line, what: "type name set here" };
            merge(&mut out, because(val, step, false));
        }
        self.aliases.remove(&variable);
        out
    }
}

// ---------- helpers ----------

/// What is known after any one of several branches
fn join_layers(layers: impl IntoIterator<Item = Layer>) -> Option<Layer> {
    let mut layers = layers.into_iter();
    let mut joined = layers.next()?;
    for layer in layers {
        for (name, slot) in layer.slots.take() {
            match (joined.slots.get_mut(&name), slot) {
                (Some(Slot::Value(a)), Slot::Value(b)) => merge(a, b),
                (None, slot) => {
                    joined.slots.insert(name, slot);
                }
                _ => {}
            }
        }
        for (name, val) in layer.declared.take() {
            joined.declared.entry(name).or_insert(val);
        }
    }
    Some(joined)
}

fn with_why(found: &mut [Found], alt: &Alt) {
    for f in found {
        f.likely |= alt.likely;
        f.steps.splice(0..0, alt.why.iter().cloned());
    }
}

fn add_why(mut alt: Alt, from: &Alt) -> Alt {
    alt.likely |= from.likely;
    let mut why = from.why.clone();
    why.extend(alt.why.into_iter().filter(|s| !from.why.contains(s)));
    why.truncate(8);
    alt.why = why;
    alt
}

/// Objects of these classes
fn objects(val: Val) -> Val {
    val.into_iter()
        .filter_map(|a| match a.ty {
            Ty::Class(c) => Some(Alt { ty: Ty::Object(c), ..a }),
            Ty::Outside(_) => Some(a),
            _ => None,
        })
        .collect()
}

/// The value says something about our own code, or that it is certainly not ours.
fn informative(val: &Val) -> bool {
    val.iter().any(|a| match &a.ty {
        Ty::Each(v) | Ty::Dict(_, v) => informative(v),
        Ty::Tuple(all) => all.iter().any(informative),
        // `Callable` does not say which function it is.
        Ty::Outside(name) => !name.starts_with("builtins.") && !name.ends_with(".Callable"),
        Ty::Result(_) | Ty::Text(_) | Ty::Answer(..) | Ty::Setter(_) => false,
        Ty::Method(inner, _) if matches!(**inner, Ty::Answer(..)) => false,
        _ => true,
    })
}

/// Which parameter gets which argument. It stops at `*args`, because then nothing is sure.
fn given_to<'f>(f: &'f Function, skip: usize, args: &[Arg]) -> Vec<(&'f Param, usize)> {
    let mut place = skip;
    let mut out = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if arg.spread {
            break;
        }
        let param = match &arg.name {
            Some(name) => f.params.iter().find(|p| p.name == *name),
            None => f.params.get(place).filter(|p| !p.spread),
        };
        place += usize::from(arg.name.is_none());
        out.extend(param.map(|p| (p, i)));
    }
    out
}

/// Rust: what the last closure among the arguments gives back
fn closure_gives(given: &[Val]) -> Option<Val> {
    let back: Val = given
        .iter()
        .rev()
        .find(|v| v.iter().any(|a| matches!(&a.ty, Ty::Method(_, n) if n == crate::lang::rust::CALLED)))?
        .iter()
        .filter_map(|a| match &a.ty {
            Ty::Method(inner, n) if n == crate::lang::rust::CALLED => Some(Alt { ty: (**inner).clone(), ..a.clone() }),
            _ => None,
        })
        .collect();
    (!back.is_empty()).then_some(back)
}

/// Rust: whether a type that a function gives back names what its caller gives it
fn mentions_given(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(n) => n.starts_with(crate::lang::rust::GIVEN),
        ExprKind::Call(f, _) => mentions_given(f),
        ExprKind::Tuple(items) | ExprKind::List(items) => items.iter().any(mentions_given),
        ExprKind::Index(base, items) => mentions_given(base) || items.iter().any(mentions_given),
        _ => false,
    }
}

fn better(hinted: Val, given: Val) -> Val {
    // A hint such as `str` or `AsyncClient` says less than the value itself.
    let exact = |h: &Alt| given.iter().filter(|g| is_exact_for(&h.ty, &g.ty)).cloned().collect::<Val>();
    if hinted.iter().any(|h| !exact(h).is_empty()) {
        let mut out = Vec::new();
        for h in &hinted {
            let better = exact(h);
            merge(&mut out, if better.is_empty() { vec![h.clone()] } else { better });
        }
        return out;
    }
    if informative(&hinted) || (!informative(&given) && !hinted.is_empty()) { hinted } else { given }
}

/// Whether a method takes `count` arguments, besides `this`
fn takes(f: &Function, count: usize) -> bool {
    let params = match f.params.first() {
        Some(p) if p.name == "this" || p.name == "self" => &f.params[1..],
        _ => &f.params[..],
    };
    let spread = params.iter().any(|p| p.spread);
    let needed = params.iter().filter(|p| p.default.is_none() && !p.spread).count();
    count >= needed && (spread || count <= params.len())
}

fn is_constructor(f: &Function) -> bool {
    f.name == "__init__" || f.name == "constructor"
}

fn has_decorator(f: &Function, name: &str) -> bool {
    f.decorators.iter().any(|d| last_name(d) == Some(name))
}

fn is_property(f: &Function) -> bool {
    f.decorators
        .iter()
        .any(|d| matches!(last_name(d), Some("property" | "cached_property" | "hybrid_property" | "computed_field")))
}

/// The name that tests use for this fixture, if the function is one.
fn fixture_name(f: &Function) -> Option<&str> {
    f.decorators.iter().find_map(|d| match &d.kind {
        ExprKind::Call(c, args) if last_name(c) == Some("fixture") => {
            let named = args.iter().find_map(|a| match &a.value.kind {
                ExprKind::Text(t) if a.name.as_deref() == Some("name") => Some(t.as_str()),
                _ => None,
            });
            Some(named.unwrap_or(&f.name))
        }
        _ if last_name(d) == Some("fixture") => Some(f.name.as_str()),
        _ => None,
    })
}

/// The functions written directly in a class, also inside `if`
fn functions(body: &[Stmt]) -> Vec<&Function> {
    let mut out = Vec::new();
    for stmt in body {
        match stmt {
            Stmt::Function(f) => out.push(f),
            Stmt::If { body, other, .. } => {
                out.extend(functions(body));
                out.extend(functions(other));
            }
            _ => {}
        }
    }
    out
}

fn inner_blocks(stmt: &Stmt) -> Vec<&[Stmt]> {
    match stmt {
        Stmt::If { body, other, .. } | Stmt::While { body, other, .. } | Stmt::For { body, other, .. } => {
            vec![body, other]
        }
        Stmt::With { body, .. } => vec![body],
        Stmt::Try { body, catches, other, last } => {
            let mut out: Vec<&[Stmt]> = vec![body, other, last];
            out.extend(catches.iter().map(|c| &c.body[..]));
            out
        }
        Stmt::Match { cases, .. } => cases.iter().map(|(_, body)| &body[..]).collect(),
        _ => Vec::new(),
    }
}

fn has_yield(body: &[Stmt]) -> bool {
    body.iter().any(|stmt| {
        let direct = match stmt {
            Stmt::Expr(e) => Some(e),
            Stmt::Assign { value, .. } => value.as_ref(),
            _ => None,
        };
        direct.is_some_and(|e| matches!(e.kind, ExprKind::Yield(_))) || inner_blocks(stmt).into_iter().any(has_yield)
    })
}

/// Every name that belongs to the function itself. Where names are `declared`, as in C#, Java and
/// Go, setting a name that the function does not declare sets a field or a name around it.
fn locals(f: &Function, declared: bool) -> HashSet<String> {
    let mut names: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
    let mut globals = HashSet::default();
    collect_locals(&f.body, &mut names, &mut globals, declared);
    names.retain(|n| !globals.contains(n));
    names
}

fn collect_locals(body: &[Stmt], names: &mut HashSet<String>, globals: &mut HashSet<String>, declared: bool) {
    let mut add = |target: &Expr| names.extend(target_names(target).into_iter().map(|(n, _)| n.to_string()));
    for stmt in body {
        match stmt {
            Stmt::Assign { targets, hint, .. } if !declared || hint.is_some() => targets.iter().for_each(&mut add),
            Stmt::Change(target, _) if !declared => add(target),
            Stmt::For { target, .. } => add(target),
            Stmt::With { items, .. } => items.iter().filter_map(|(_, t)| t.as_ref()).for_each(&mut add),
            _ => {}
        }
    }
    for stmt in body {
        match stmt {
            Stmt::Global(all) => globals.extend(all.iter().cloned()),
            Stmt::Import { dotted, known_as, .. } => {
                let name = known_as.as_deref().unwrap_or(dotted.split('.').next().unwrap_or(dotted));
                names.insert(name.to_string());
            }
            Stmt::From { names: all, .. } => names.extend(all.iter().map(|n| n.known_as.clone())),
            Stmt::Function(f) => {
                names.insert(f.name.clone());
            }
            Stmt::Class(c) => {
                names.insert(c.name.clone());
            }
            Stmt::Try { catches, .. } => names.extend(catches.iter().filter_map(|c| c.known_as.clone())),
            Stmt::If { test, .. } | Stmt::While { test, .. } => named(test, names),
            Stmt::Expr(e) | Stmt::Return(Some(e), _) | Stmt::Assign { value: Some(e), .. } => named(e, names),
            _ => {}
        }
        for inner in inner_blocks(stmt) {
            collect_locals(inner, names, globals, declared);
        }
    }
}

/// Names set with `:=`
fn named(e: &Expr, names: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Named(n, value) => {
            names.insert(n.clone());
            named(value, names);
        }
        ExprKind::Binary(_, a, b) => {
            named(a, names);
            named(b, names);
        }
        ExprKind::Other(all) | ExprKind::Tuple(all) | ExprKind::List(all) => all.iter().for_each(|e| named(e, names)),
        ExprKind::Call(f, args) => {
            named(f, names);
            args.iter().for_each(|a| named(&a.value, names));
        }
        ExprKind::Comprehension { parts, .. } => {
            for part in parts {
                if let CompPart::If(test) = part {
                    named(test, names);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each function here uses the one before it twice.
    #[test]
    fn a_router_is_kept_once() {
        let mut code = String::from("from flask import Blueprint\n\ndef make_0():\n    return Blueprint('ships', __name__, url_prefix='/ships')\n");
        for i in 1..=10 {
            let before = i - 1;
            code += &format!("\ndef make_{i}():\n    first = make_{before}()\n    return first or make_{before}()\n");
        }
        code += "\nships = make_10()\n\n@ships.route('/all')\ndef all_ships():\n    return []\n";
        let folder = std::env::temp_dir().join(format!("codemozo-routers-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("harbor")).unwrap();
        std::fs::write(folder.join("harbor/app.py"), code).unwrap();
        let world = crate::world::load(std::slice::from_ref(&folder), "").unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let names = Names::new(&world);
        let mut linker = Linker::new(&names, HashMap::default());
        linker.read();
        assert_eq!(linker.asked.values().map(|asked| asked.routers.list.len()).max(), Some(1));
    }
}
