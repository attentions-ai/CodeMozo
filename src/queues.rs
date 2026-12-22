//! Links the code that puts a job in a queue or sends a message to the code that handles it.
//!
//! Three ways of naming the handler are read:
//!
//! - **By the function or the class.** Celery's `haul.delay(...)`, dramatiq's `sound.send(...)` and
//!   RQ's `weigh.delay(...)` name the function, and Sidekiq's `RigWorker.perform_async(...)` and Active Job's
//!   `PaintJob.perform_later(...)` the class, whose `perform` does the job. The linker knows what
//!   the name means, so it makes these links itself (`link/posting.rs`).
//! - **By the name of a task.** Celery's `app.send_task("tow.release")` names a task by the name
//!   that its mark gives it, or else by the path of its function, as `tow.tasks.haul`.
//! - **By the name of a topic or a queue.** Spring's `kafkaTemplate.send("bell.rung", ...)` reaches
//!   each function marked `@KafkaListener(topics = "bell.rung")`, and
//!   `rabbitTemplate.convertAndSend("bell.polish", ...)` each one marked
//!   `@RabbitListener(queues = "bell.polish")`.
//!
//! A name counts only when the code says it: as text, or as a constant that the linker follows. A
//! name that is made when the code runs, or that a setting gives, is reported as unresolved.
//!
//! A name is not enough between repositories: two of them can each have a topic `orders` on a
//! broker of their own. So a handler in the same repository is certain, and one in another
//! repository is only likely, and its proof says why. A task of Celery has one handler: the one of
//! the same repository, or else the only one of the others. A topic can have many listeners, and
//! each one is linked.

use crate::facts::{Expr, ExprKind, Function, Line, Module, Stmt};
use crate::fast::{HashMap, HashSet};
use crate::lang::Lang;
use crate::map::{Link, LinkKind, Unresolved};
use crate::names::{Def, Kind, Names, Step, SymId, Target};
use crate::world::FileId;

pub const USED: &str = "used here";
pub const TASK_MARK: &str = "this mark makes the function a task";
pub const ACTOR_MARK: &str = "this mark makes the function an actor";
pub const JOB_CLASS: &str = "this class is a job, and its `perform` does it";
const TASK_NAMED: &str = "this mark gives the task its name";
const TASK_PATH: &str = "the name of the task is the path of this function";
const HEARS: &str = "this mark says that the function gets the messages";
const ELSEWHERE: &str = "it is in another repository, and nothing says that both use one broker";

/// The name is not in the code
pub const MADE_LATER: &str = "the name is made when the code runs";
pub const FROM_SETTING: &str = "a setting gives the name, and the running system can give another";
pub const THROUGH_EXCHANGE: &str = "the message goes through an exchange, and which queue gets it is not read";
pub const NO_NAME: &str = "the mark gives no name that can be read";
pub const CHOSEN_LATER: &str = "the class of the job is chosen when the code runs";
pub const IN_MESSAGE: &str = "the call gives no name: the message or the settings of the sender name it";
pub const JOB_MARK: &str = "this mark makes the function a job";

/// What carries a message. A name of one is no name of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bus {
    Celery,
    Kafka,
    Rabbit,
}

/// A place that sends by a name
#[derive(Debug, Clone)]
pub struct Sent {
    pub from: SymId,
    pub file: FileId,
    pub line: Line,
    pub bus: Bus,
    /// The name, or why the code does not say it
    pub name: Result<String, &'static str>,
    /// The call, as `send_task`, for the report of a name that is not known
    pub call: &'static str,
    /// How the name got there, as the line of a constant
    pub why: Vec<Step>,
}

/// A function that a mark makes the handler of a topic or a queue
#[derive(Debug, Clone)]
pub struct Heard {
    pub by: SymId,
    pub file: FileId,
    /// The line of the mark
    pub line: Line,
    pub bus: Bus,
    pub name: Result<String, &'static str>,
    pub mark: &'static str,
}

/// What the linker saw of names of tasks, topics and queues
#[derive(Default)]
pub struct Posts {
    pub sent: Vec<Sent>,
    pub heard: Vec<Heard>,
    /// Jobs whose class the code does not say
    pub unclear: Vec<Unresolved>,
    seen: HashSet<(SymId, Line, bool, Option<String>)>,
}

impl Posts {
    pub fn send(&mut self, sent: Sent) {
        if self.seen.insert((sent.from, sent.line, true, sent.name.clone().ok())) {
            self.sent.push(sent);
        }
    }

    pub fn hear(&mut self, heard: Heard) {
        if self.seen.insert((heard.by, heard.line, false, heard.name.clone().ok())) {
            self.heard.push(heard);
        }
    }
}

/// The library whose mark makes a Python function a job
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Library {
    Celery,
    Dramatiq,
    /// RQ, and its `django_rq`
    Rq,
}

/// The name that a mark gives a task
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskName {
    /// None: the name is the path of the function
    Path,
    Given(String),
    /// One that is not text
    Unclear,
}

pub struct TaskMark {
    pub library: Library,
    pub line: Line,
    pub name: TaskName,
}

/// Whether the file imports a name from a module, or from one inside it
fn imports(module: &Module, name: &str, from: &str) -> bool {
    let inside = |dotted: &str| dotted == from || dotted.strip_prefix(from).is_some_and(|rest| rest.starts_with('.'));
    module.body.iter().any(|s| matches!(s, Stmt::From { dotted, names, .. } if inside(dotted) && names.iter().any(|i| i.known_as == name)))
}

/// What a mark makes a Python function: a task of Celery, as `@shared_task` or `@app.task(name="x")`,
/// an actor of dramatiq, as `@dramatiq.actor`, or a job of RQ, as `@job("low")`. `module` is the
/// file of the function.
pub fn task_mark(f: &Function, module: &Module) -> Option<TaskMark> {
    for d in &f.decorators {
        let (at, args) = match &d.kind {
            ExprKind::Call(callee, args) => (&**callee, &args[..]),
            _ => (d, &[][..]),
        };
        let library = match &at.kind {
            ExprKind::Name(n) if n == "shared_task" => Library::Celery,
            // Other libraries have a mark `task` too, so the file must take it from Celery.
            ExprKind::Name(n) if n == "task" && imports(module, n, "celery") => Library::Celery,
            ExprKind::Attr(_, n) if n == "task" || n == "shared_task" => Library::Celery,
            ExprKind::Name(n) if n == "actor" && imports(module, n, "dramatiq") => Library::Dramatiq,
            ExprKind::Attr(base, n) if n == "actor" && matches!(&base.kind, ExprKind::Name(b) if b == "dramatiq") => Library::Dramatiq,
            ExprKind::Name(n) if n == "job" && (imports(module, n, "rq") || imports(module, n, "django_rq")) => Library::Rq,
            _ => continue,
        };
        let name = match args.iter().find(|a| a.name.as_deref() == Some("name")).map(|a| &a.value.kind) {
            None => TaskName::Path,
            Some(ExprKind::Text(name)) => TaskName::Given(name.clone()),
            Some(_) => TaskName::Unclear,
        };
        return Some(TaskMark { library, line: d.line, name });
    }
    None
}

/// The mark of a symbol that is a task or an actor
pub fn task_of(n: &Names, symbol: SymId) -> Option<TaskMark> {
    let s = &n.symbols[symbol];
    if !matches!(s.kind, Kind::Function | Kind::Method) || n.world.files[s.file].lang != Lang::Python {
        return None;
    }
    let module = &n.world.files[s.file].module;
    s.defs.iter().find_map(|d| match d {
        Def::Function(f) => task_mark(f, module),
        _ => None,
    })
}

/// A constant of Ruby as the code writes it, as `Sidekiq::Worker`
pub fn constant(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(name) => Some(name.trim_start_matches("::").to_string()),
        ExprKind::Attr(base, name) => Some(format!("{}::{name}", constant(base)?)),
        _ => None,
    }
}

/// Whether a parent of a Ruby class, as the code writes it, makes the class a job
pub fn is_job_parent(name: &str) -> bool {
    matches!(name, "Sidekiq::Worker" | "Sidekiq::Job" | "Sidekiq::IterableJob" | "ActiveJob::Base" | "ApplicationJob")
}

#[derive(Default)]
pub struct Followed {
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
}

pub fn follow(n: &Names, posts: &Posts) -> Followed {
    let mut out = Followed::default();
    for unclear in &posts.unclear {
        if !out.unresolved.contains(unclear) {
            out.unresolved.push(unclear.clone());
        }
    }
    if posts.sent.is_empty() && posts.heard.is_empty() {
        return out;
    }
    let repo = |s: SymId| n.world.files[n.symbols[s].file].repo;
    let in_test = |s: SymId| n.world.files[n.symbols[s].file].is_test;
    // The tasks of Celery by the name that their mark gives, and each task with its mark
    let mut named: HashMap<&str, Vec<(SymId, Line)>> = HashMap::default();
    let mut tasks: HashMap<SymId, TaskMark> = HashMap::default();
    if posts.sent.iter().any(|s| s.bus == Bus::Celery) {
        for id in 0..n.symbols.len() {
            if let Some(mark) = task_of(n, id).filter(|m| m.library == Library::Celery) {
                tasks.insert(id, mark);
            }
        }
        for (id, mark) in &tasks {
            if let TaskName::Given(name) = &mark.name {
                named.entry(name.as_str()).or_default().push((*id, mark.line));
            }
        }
    }
    // The listeners of each topic and queue
    let mut listeners: HashMap<(Bus, &str), Vec<&Heard>> = HashMap::default();
    for heard in &posts.heard {
        match &heard.name {
            Ok(name) => listeners.entry((heard.bus, name.as_str())).or_default().push(heard),
            Err(why) => out.unresolved.push(Unresolved { from: heard.by, line: heard.line, name: heard.mark.to_string(), why: why.to_string(), maybe: Vec::new() }),
        }
    }
    for sent in &posts.sent {
        let name = match &sent.name {
            Ok(name) => name.as_str(),
            Err(why) => {
                out.unresolved.push(Unresolved { from: sent.from, line: sent.line, name: sent.call.to_string(), why: why.to_string(), maybe: Vec::new() });
                continue;
            }
        };
        let mut proof = vec![Step { file: sent.file, line: sent.line, what: USED }];
        proof.extend(sent.why.iter().filter(|s| (s.file, s.line) != (sent.file, sent.line)).cloned());
        // Each handler, with the step that says why it is one
        let mut handlers: Vec<(SymId, Step)> = Vec::new();
        if sent.bus == Bus::Celery {
            let by_name = |id: &(SymId, Line)| (id.0, Step { file: n.symbols[id.0].file, line: id.1, what: TASK_NAMED });
            // The path of a function, as the file that names it would import it
            let by_path = |file: FileId| {
                n.dotted(file, name).into_iter().filter_map(|f| match f.target {
                    Target::Symbol(s) if !f.likely && tasks.get(&s).is_some_and(|m| m.name == TaskName::Path) => {
                        Some((s, Step { file: n.symbols[s].file, line: n.symbols[s].line, what: TASK_PATH }))
                    }
                    _ => None,
                })
            };
            let all: Vec<(SymId, Step)> = named.get(name).into_iter().flatten().map(by_name).collect();
            handlers = all.iter().filter(|(s, _)| repo(*s) == repo(sent.from)).cloned().collect();
            if handlers.is_empty() {
                handlers = by_path(sent.file).collect();
            }
            if handlers.is_empty() {
                // Another repository's task, by the name of its mark, or by its path as its own
                // repository imports it
                handlers = all;
                let mut files: Vec<FileId> = tasks.iter().filter(|(_, m)| m.name == TaskName::Path).map(|(s, _)| n.symbols[*s].file).collect();
                files.sort_unstable();
                files.dedup();
                for file in files.into_iter().filter(|f| n.world.files[*f].repo != repo(sent.from)) {
                    for found in by_path(file) {
                        if n.symbols[found.0].file == file && !handlers.iter().any(|(s, _)| *s == found.0) {
                            handlers.push(found);
                        }
                    }
                }
            }
            handlers.sort_by_key(|(s, _)| *s);
            handlers.dedup_by_key(|(s, _)| *s);
            // A test stands in for nothing: real code does not send to a task of the tests.
            if !in_test(sent.from) {
                handlers.retain(|(s, _)| !in_test(*s));
            }
            // A task has one handler. With more, nothing says which one is meant.
            if handlers.len() > 1 {
                let maybe = handlers.iter().map(|(s, _)| *s).collect();
                out.unresolved.push(Unresolved { from: sent.from, line: sent.line, name: name.to_string(), why: "more than one task has this name".into(), maybe });
                continue;
            }
        } else {
            for heard in listeners.get(&(sent.bus, name)).into_iter().flatten() {
                if in_test(sent.from) || !in_test(heard.by) {
                    handlers.push((heard.by, Step { file: heard.file, line: heard.line, what: HEARS }));
                }
            }
        }
        for (to, step) in handlers {
            let mut proof = proof.clone();
            let elsewhere = repo(to) != repo(sent.from);
            proof.push(step.clone());
            if elsewhere {
                proof.push(Step { what: ELSEWHERE, ..step });
            }
            out.links.push(Link { from: sent.from, to, kind: LinkKind::Queue, line: sent.line, likely: elsewhere, proof });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_parents() {
        for name in ["Sidekiq::Worker", "Sidekiq::Job", "Sidekiq::IterableJob", "ActiveJob::Base", "ApplicationJob"] {
            assert!(is_job_parent(name), "{name}");
        }
        for name in ["Worker", "Sidekiq", "ApplicationRecord", "Job"] {
            assert!(!is_job_parent(name), "{name}");
        }
    }
}
