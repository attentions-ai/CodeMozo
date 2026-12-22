//! Uses that the code names in text: a module that `importlib.import_module("latch.locks")` takes
//! in, a method that Ruby's `bolt.send(:slide)` calls, a class that Java's
//! `Class.forName("harbor.latch.Hasp")` finds and a member that `getMethod("close")` finds.
//!
//! A name counts only when the code writes it as text. Then the use is as certain as the same use
//! written plainly. A name that is made when the code runs is linked to nothing: the use is
//! reported as unresolved, with the reason, when the code says which class or module it is in.

use super::*;

/// The reasons for a use that is reported as unresolved
pub(super) const MODULE_LATER: &str = "import: the name of the module is made when the code runs";
pub(super) const CLASS_LATER: &str = "the name of the class is made when the code runs";
pub(super) const MEMBER_LATER: &str = "the name is made when the code runs";

/// Ruby: the calls that take the name of a method as their first argument
const RUBY_SENDS: &[&str] = &["send", "public_send", "__send__"];
/// Java: the calls on a class that take the name of one of its members
const JAVA_FINDS: &[&str] = &["getMethod", "getDeclaredMethod", "getField", "getDeclaredField"];

impl<'a> Linker<'a> {
    /// Ruby: `bolt.send(:slide, 2)` calls `slide` of the bolt. Gives the method as the thing that
    /// is called, so that the rest of the call is read as `bolt.slide(2)` is. A class that has a
    /// `send` of its own is left alone.
    pub(super) fn sent_by_name(&mut self, e: &'a Expr, function: &'a Expr, callee: &Val, args: &'a [Arg], env: &mut Env<'a>) -> Option<Val> {
        if self.n.world.files[env.file].lang != Lang::Ruby || callee.iter().any(|a| matches!(a.ty, Ty::Function(..))) {
            return None;
        }
        let on = match &function.kind {
            ExprKind::Attr(base, method) if RUBY_SENDS.contains(&method.as_str()) => self.quiet(base, Role::Base, env),
            ExprKind::Name(method) if RUBY_SENDS.contains(&method.as_str()) => one(Ty::Object(env.object?)),
            _ => return None,
        };
        let first = args.first().filter(|a| a.name.is_none() && !a.spread)?;
        let in_code = on.iter().any(|a| matches!(a.ty, Ty::Object(_) | Ty::Class(_)));
        match self.constant_text(&first.value, env) {
            Some(name) => Some(self.attr(on, &name, e.line, Role::Callee, env)),
            _ if in_code => {
                self.later(env, e.line, last_name(function).unwrap_or("send"), MEMBER_LATER);
                None
            }
            _ => None,
        }
    }

    /// A call that finds a module, a class or a member by a name in text. Gives what the call
    /// gives back when that is known: the module, or the class.
    pub(super) fn hidden(&mut self, e: &'a Expr, function: &'a Expr, callee: &Val, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Option<Val> {
        // The text that the code gives: written in the call, or a constant.
        let texts: Vec<Option<String>> = args.iter().take(2).map(|a| (a.name.is_none() && !a.spread).then(|| self.constant_text(&a.value, env)).flatten()).collect();
        let text = |i: usize| texts.get(i).cloned().flatten();
        match self.n.world.files[env.file].lang {
            Lang::Python => {
                let outside = |name: &str| callee.iter().any(|a| matches!(&a.ty, Ty::Outside(n) if n == name));
                if !outside("importlib.import_module") && !outside("builtins.__import__") {
                    return None;
                }
                // `import_module(".locks", "latch")` starts at the package that the code names.
                let dotted = match (text(0), text(1)) {
                    (Some(name), _) if !name.starts_with('.') => Some(name),
                    (Some(name), Some(package)) if !name.starts_with("..") => Some(format!("{package}{name}")),
                    _ => None,
                };
                let Some(dotted) = dotted else {
                    self.later(env, e.line, last_name(function).unwrap_or("import_module"), MODULE_LATER);
                    return None;
                };
                let place = self.n.module(env.file, 0, &dotted);
                self.import(env, place.clone(), &dotted, e.line);
                let Where::Found(mut found) = place else { return None };
                // `__import__("latch.locks")` gives the package `latch`, which is not followed.
                if outside("builtins.__import__") {
                    return None;
                }
                found.retain(|f| matches!(f.target, Target::File(_)));
                for f in &mut found {
                    f.steps.insert(0, Step { file: env.file, line: e.line, what: "imported here" });
                }
                (!found.is_empty()).then(|| found.into_iter().map(|f| Alt { ty: Ty::Module(match f.target { Target::File(file) => file, _ => unreachable!("kept above") }), likely: f.likely, why: f.steps }).collect())
            }
            Lang::Java | Lang::Kotlin => {
                let ExprKind::Attr(base, method) = &function.kind else { return None };
                if method == "forName" && matches!(&base.kind, ExprKind::Name(n) if n == "Class") {
                    let Some(name) = text(0) else {
                        // Text with a value put in. A name that a variable holds may be any class.
                        if args.first().is_some_and(|a| !matches!(a.value.kind, ExprKind::Name(_))) || given.first().is_some_and(|v| v.iter().any(|a| matches!(a.ty, Ty::Text(_)))) {
                            self.later(env, e.line, "forName", CLASS_LATER);
                        }
                        return None;
                    };
                    // `harbor.latch.Hasp` is the class `Hasp` of the package `harbor.latch`.
                    let (space, class) = name.rsplit_once('.')?;
                    let found = self.n.space_attr(env.file, space, class);
                    let mut out = Vec::new();
                    for f in found {
                        if let Target::Symbol(s) = f.target
                            && self.n.symbols[s].kind == Kind::Class
                        {
                            self.emit(env, s, LinkKind::Ref, e.line, f.likely, &f.steps);
                            out.push(Alt { ty: Ty::Class(s), likely: f.likely, why: f.steps });
                        }
                    }
                    return (!out.is_empty()).then_some(out);
                }
                if !JAVA_FINDS.contains(&method.as_str()) {
                    return None;
                }
                // `Hasp.class` is the class itself.
                let base = match &base.kind {
                    ExprKind::Other(inside) if inside.len() == 1 => &inside[0],
                    _ => base,
                };
                let on = self.quiet(base, Role::Base, env);
                for alt in &on {
                    let Ty::Class(class) = alt.ty else { continue };
                    match text(0) {
                        Some(name) => {
                            let name = name.as_str();
                            // Java keeps the fields apart from the methods.
                            let member = match method.ends_with("Field") {
                                true => self.field(class, name).or_else(|| self.find_member(class, name)),
                                false => self.find_member(class, name),
                            };
                            if let Some(member) = member {
                                self.emit(env, member, LinkKind::Ref, e.line, alt.likely, &alt.why);
                            }
                        }
                        None => self.later(env, e.line, method, MEMBER_LATER),
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The text that the code gives for sure: written in place, or a constant that is set once,
    /// to text. A local variable is no constant: the code can give it another value on the way.
    pub(super) fn constant_text(&mut self, e: &'a Expr, env: &Env<'a>) -> Option<String> {
        if let ExprKind::Text(text) = &e.kind {
            return Some(text.clone());
        }
        let symbol = self.constant_symbol(e, env)?;
        let symbol = &self.n.symbols[symbol];
        match &symbol.defs[..] {
            [Def::Value { value: Some(Expr { kind: ExprKind::Text(text), .. }), .. }] if symbol.kind == Kind::Variable && !text.is_empty() => Some(text.clone()),
            _ => None,
        }
    }

    /// The constant that an expression names: a variable of a module or of a class, never one of
    /// a function
    pub(super) fn constant_symbol(&mut self, e: &'a Expr, env: &Env<'a>) -> Option<SymId> {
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

    /// Reports a use whose name is made when the code runs.
    pub(super) fn later(&mut self, env: &Env<'a>, line: Line, name: &str, why: &str) {
        if env.emit && line != 0 {
            self.named_later.push(Unresolved { from: env.from, line, name: name.to_string(), why: why.to_string(), maybe: Vec::new() });
        }
    }
}
