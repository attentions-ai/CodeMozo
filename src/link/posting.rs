//! Sees where the code puts a job in a queue or sends a message, and where a function is marked as
//! the one that gets the messages of a topic. `queues.rs` describes what is read and how a name
//! finds its handler.
//!
//! A job named by its function or its class is linked here, because the linker knows what the name
//! means. A task, topic or queue named by text is only remembered, for `queues.rs` to link.

use super::*;
use crate::queues::{self, Bus, Heard, Library, Sent};

/// Celery: the methods of a task that put it in the queue, or make a call of it to send later
/// RQ has `delay` too.
const CELERY_SENDS: [&str; 6] = ["delay", "apply_async", "s", "si", "signature", "subtask"];
const DRAMATIQ_SENDS: [&str; 2] = ["send", "send_with_options"];
/// Sidekiq and Active Job: the methods of a job class that put the job in the queue
const RUBY_SENDS: [&str; 4] = ["perform_async", "perform_in", "perform_at", "perform_later"];

/// The class of an object from outside the code, by its last name: `KafkaTemplate` for
/// `org.springframework.kafka.core.KafkaTemplate`
fn outside_class(val: &Val) -> Option<&str> {
    val.iter().find_map(|alt| match &alt.ty {
        Ty::Outside(name) | Ty::Result(name) => name.rsplit('.').next(),
        _ => None,
    })
}

/// The one text that a value is, or why the code does not say it
fn named(val: &Val) -> Result<(String, Vec<Step>), &'static str> {
    let mut texts = val.iter().filter_map(|alt| match &alt.ty {
        Ty::Text(text) => Some((text.as_known(), &alt.why)),
        _ => None,
    });
    match (texts.next(), texts.next()) {
        (Some((Some(text), _)), None) if text.contains("${") || text.contains("#{") => Err(queues::FROM_SETTING),
        (Some((Some(text), why)), None) if !text.is_empty() => Ok((text, why.clone())),
        _ => Err(queues::MADE_LATER),
    }
}

impl<'a> Linker<'a> {
    /// The one name that the code gives for sure: text written in place, or a constant that is
    /// set once, to text. A variable of a function is no constant, because the code can give it
    /// another value on the way, so its name is one that is made when the code runs.
    fn named_at(&mut self, e: &'a Expr, val: &Val, env: &Env<'a>) -> Result<(String, Vec<Step>), &'static str> {
        match named(val) {
            Ok(_) if !self.is_constant_text(e, env) => Err(queues::MADE_LATER),
            other => other,
        }
    }

    fn is_constant_text(&mut self, e: &'a Expr, env: &Env<'a>) -> bool {
        if matches!(e.kind, ExprKind::Text(_)) {
            return true;
        }
        let Some(symbol) = self.constant_symbol(e, env) else { return false };
        let symbol = &self.n.symbols[symbol];
        symbol.kind == Kind::Variable && matches!(&symbol.defs[..], [Def::Value { value: Some(Expr { kind: ExprKind::Text(_), .. }), .. }])
    }

    /// The constant that an expression names: a variable of a module or of a class, never one of
    /// a function
    fn constant_symbol(&mut self, e: &'a Expr, env: &Env<'a>) -> Option<SymId> {
        let one = |found: Vec<Found>| match &found[..] {
            [Found { target: Target::Symbol(symbol), likely: false, .. }] => Some(*symbol),
            _ => None,
        };
        match &e.kind {
            ExprKind::Name(name) => one(self.place(e, env)).or_else(|| self.field(env.class?, name)),
            ExprKind::Attr(base, name) => match one(self.place(base, env)) {
                Some(class) if self.n.symbols[class].kind == Kind::Class => self.field(class, name).or_else(|| self.n.member(class, name)),
                _ => one(self.place(e, env)),
            },
            _ => None,
        }
    }

    /// A call that puts a job in a queue or sends a message
    pub(super) fn posted(&mut self, e: &'a Expr, function: &'a Expr, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) {
        let ExprKind::Attr(base, method) = &function.kind else { return };
        if !env.emit || e.line == 0 {
            return;
        }
        let lang = self.n.world.files[env.file].lang;
        match lang {
            Lang::Python if CELERY_SENDS.contains(&method.as_str()) || DRAMATIQ_SENDS.contains(&method.as_str()) => {
                let on = self.quiet(base, Role::Base, env);
                for alt in &on {
                    let Ty::Function(f, _) = alt.ty else { continue };
                    let Some(mark) = queues::task_of(self.n, f) else { continue };
                    let (fits, what) = match mark.library {
                        Library::Celery => (CELERY_SENDS.contains(&method.as_str()), queues::TASK_MARK),
                        Library::Dramatiq => (DRAMATIQ_SENDS.contains(&method.as_str()), queues::ACTOR_MARK),
                        Library::Rq => (method == "delay", queues::JOB_MARK),
                    };
                    if !fits {
                        continue;
                    }
                    let mut why = alt.why.clone();
                    why.push(Step { file: self.n.symbols[f].file, line: mark.line, what });
                    // The name of the function was a use of it. It is this use, said better.
                    self.links.remove(&(env.from, f, LinkKind::Ref, base.line));
                    self.emit(env, f, LinkKind::Queue, e.line, alt.likely, &why);
                }
            }
            Lang::Python if method == "send_task" => {
                let name = given.first().filter(|_| args.first().is_some_and(|a| a.name.is_none() && !a.spread));
                let Some(name) = name else { return };
                let (name, why) = match self.named_at(&args[0].value, name, env) {
                    Ok((name, why)) => (Ok(name), why),
                    Err(why) => (Err(why), Vec::new()),
                };
                self.posts.send(Sent { from: env.from, file: env.file, line: e.line, bus: Bus::Celery, name, call: "send_task", why });
            }
            Lang::Ruby if RUBY_SENDS.contains(&method.as_str()) => {
                // `PaintJob.set(wait: 60).perform_later(...)`
                let class = match &base.kind {
                    ExprKind::Call(inner, _) => match &inner.kind {
                        ExprKind::Attr(class, set) if set == "set" => class,
                        _ => base,
                    },
                    _ => base,
                };
                // `self.class.perform_later(...)` in a method of a job puts the job in again.
                let own = matches!(&class.kind, ExprKind::Attr(me, name) if name == "class" && matches!(&me.kind, ExprKind::Name(n) if n == "self"));
                let on = match (own, env.object.or(env.class)) {
                    (true, Some(c)) => one(Ty::Class(c)),
                    _ => self.quiet(class, Role::Base, env),
                };
                let mut known = false;
                for alt in &on {
                    let Ty::Class(c) = alt.ty else { continue };
                    known = true;
                    // A class with a method of that name of its own is no job of a library.
                    if self.ruby_class_method(c, method).is_some() || !self.is_job(c) {
                        continue;
                    }
                    // The work of a job is in `perform`, and of a job in steps in `each_iteration`.
                    let work = |l: &mut Self, name: &str| l.find_member(c, name).filter(|m| l.n.symbols[*m].kind == Kind::Method);
                    let Some(does) = work(self, "perform").or_else(|| work(self, "each_iteration")) else { continue };
                    let mut why = alt.why.clone();
                    why.push(Step { file: self.n.symbols[c].file, line: self.n.symbols[c].line, what: queues::JOB_CLASS });
                    self.emit(env, does, LinkKind::Queue, e.line, alt.likely, &why);
                }
                // A class that a variable or a call gives, as `job_class.perform_later(...)`. A
                // constant that was not read is a job of a library, and nothing is said of it.
                if !known && !own && queues::constant(class).is_none_or(|name| !name.split("::").all(|part| part.starts_with(char::is_uppercase))) {
                    self.posts.unclear.push(Unresolved { from: env.from, line: e.line, name: method.clone(), why: queues::CHOSEN_LATER.into(), maybe: Vec::new() });
                }
            }
            Lang::Java | Lang::Kotlin if matches!(method.as_str(), "send" | "convertAndSend") => {
                let on = self.quiet(base, Role::Base, env);
                let Some(class) = outside_class(&on) else { return };
                let plain = args.iter().filter(|a| a.name.is_none()).count();
                // The last argument can be a function that changes the message before it goes.
                let extra = usize::from(args.last().is_some_and(|a| matches!(a.value.kind, ExprKind::Func(_) | ExprKind::Lambda(..))));
                let direct = |val: Option<&Val>| val.is_some_and(|v| matches!(named(v), Err(_)) && v.iter().any(|a| matches!(&a.ty, Ty::Text(t) if t.as_known().as_deref() == Some(""))));
                let (bus, at, call) = match (class, method.as_str()) {
                    ("KafkaTemplate", "send") if plain >= 2 => (Bus::Kafka, Ok(0), "KafkaTemplate.send"),
                    ("KafkaTemplate", "send") => (Bus::Kafka, Err(queues::IN_MESSAGE), "KafkaTemplate.send"),
                    // With a routing key alone the message goes to the queue of that name. With
                    // an exchange before it, the queue is whichever one is bound to the key,
                    // unless the exchange is `""`, the one that sends to the queue of that name.
                    ("RabbitTemplate" | "AmqpTemplate", _) if plain - extra == 2 => (Bus::Rabbit, Ok(0), "RabbitTemplate.convertAndSend"),
                    ("RabbitTemplate" | "AmqpTemplate", _) if plain - extra >= 3 && direct(given.first()) => (Bus::Rabbit, Ok(1), "RabbitTemplate.convertAndSend"),
                    ("RabbitTemplate" | "AmqpTemplate", _) if plain - extra >= 3 => (Bus::Rabbit, Err(queues::THROUGH_EXCHANGE), "RabbitTemplate.convertAndSend"),
                    ("RabbitTemplate" | "AmqpTemplate", _) => (Bus::Rabbit, Err(queues::IN_MESSAGE), "RabbitTemplate.convertAndSend"),
                    _ => return,
                };
                let (name, why) = match at.map(|i| given.get(i).zip(args.get(i)).map(|(val, arg)| self.named_at(&arg.value, val, env))) {
                    Ok(Some(Ok((name, why)))) => (Ok(name), why),
                    Ok(Some(Err(why))) | Err(why) => (Err(why), Vec::new()),
                    Ok(None) => return,
                };
                self.posts.send(Sent { from: env.from, file: env.file, line: e.line, bus, name, call, why });
            }
            _ => {}
        }
    }

    /// Ruby: whether a class is a job of Sidekiq or Active Job: it, or a class above it, includes
    /// `Sidekiq::Worker` or `Sidekiq::Job`, or is built on `ActiveJob::Base` or `ApplicationJob`.
    fn is_job(&mut self, class: SymId) -> bool {
        let n = self.n;
        let classes = self.order(class).classes.clone();
        classes.into_iter().any(|c| {
            n.symbols[c].name() == "ApplicationJob"
                || std::iter::once(c).chain(n.parts_of(c).iter().copied()).flat_map(|p| n.symbols[p].defs.iter()).any(|d| match d {
                    Def::Class(def) => def.bases.iter().filter_map(|b| queues::constant(&b.value)).any(|name| queues::is_job_parent(&name)),
                    _ => false,
                })
        })
    }

    /// Spring: a mark that makes a function the one that gets the messages of a topic of Kafka or
    /// of a queue of RabbitMQ, as `@KafkaListener(topics = "bell.rung")`
    pub(super) fn hears(&mut self, decorator: &'a Expr, handler: SymId, env: &mut Env<'a>) {
        if !env.emit || !matches!(self.n.world.files[env.file].lang, Lang::Java | Lang::Kotlin) {
            return;
        }
        let ExprKind::Other(parts) = &decorator.kind else { return };
        let Some(ExprKind::Name(mark)) = parts.first().map(|p| &p.kind) else { return };
        let (bus, key, mark) = match mark.as_str() {
            "KafkaListener" => (Bus::Kafka, "topics", "KafkaListener"),
            "RabbitListener" => (Bus::Rabbit, "queues", "RabbitListener"),
            _ => return,
        };
        // A mark of that name that the code defines is not Spring's.
        if self.n.lookup(env.file, mark).iter().any(|f| matches!(f.target, Target::Symbol(_) | Target::File(_))) {
            return;
        }
        let mut values: Vec<&'a Expr> = Vec::new();
        for part in &parts[1..] {
            let ExprKind::Dict(items) = &part.kind else { continue };
            for (name, value) in items {
                if matches!(name.as_ref().map(|k| &k.kind), Some(ExprKind::Text(k)) if k == key) {
                    match &value.kind {
                        ExprKind::List(all) | ExprKind::Tuple(all) | ExprKind::Other(all) => values.extend(all),
                        _ => values.push(value),
                    }
                }
            }
        }
        let file = env.file;
        let heard = |name| Heard { by: handler, file, line: decorator.line, bus, name, mark };
        if values.is_empty() {
            self.posts.hear(heard(Err(queues::NO_NAME)));
        }
        for value in values {
            let val = self.quiet(value, Role::Use, env);
            let name = self.named_at(value, &val, env).map(|(name, _)| name);
            self.posts.hear(heard(name));
        }
    }
}
