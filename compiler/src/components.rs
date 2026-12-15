//! The methods the compiler writes for component types (docs/proposals/ui.md, F5 and F6).
//!
//! A struct that `implements ui.Component` gets four methods, written as Uni text and parsed
//! into its body before the program is checked, so they are checked, monomorphized and
//! generated like any other method, in the component's own module:
//!
//! - `ui_instance(own self): ui.Mounted` hands the component to the framework, with its
//!   `view`, the two methods below and a name that tells component types apart;
//! - `ui_props(mut self, own fresh: S)` moves the props (every field not marked `@state`) of a
//!   new value, made by the parent's view, into the one the framework keeps, whose `@state`
//!   fields stay;
//! - `ui_same(self, other: S): bool` tells whether `other`'s props are this one's, each compared
//!   with `==` where that says whether it changed (`__same_props`), so that the framework
//!   keeps a component's view when its parent is built again with the same props; never for a
//!   component marked `@memo(false)`;
//! - `ui_listen(mut self, log: shared mut ui.EventLog)` points each `ui.Event<T>` field at a
//!   log, for a component started on its own by `ui.testing`.
//!
//! The text of each module's methods is a file of its own in the `Source`, so a span inside it
//! is a plain offset, as for any file; the checker drops the errors found there when the
//! component itself has one (a missing `view`, say), which says more.

use crate::ast;
use crate::diag::Diagnostic;
use crate::modules::Module;
use crate::source::Source;

/// The name a module's file gives the standard library's `ui`, if it imports it: `ui`, or the
/// name after `as`. Inside `ui` itself, its own names need no prefix.
fn ui_prefix(m: &Module) -> Option<String> {
    if m.name == "ui" && m.root.as_os_str() == "<std>" {
        return Some(String::new());
    }
    for item in &m.ast.items {
        if let ast::Item::Import(imp) = item {
            if imp.c_header.is_none() && !imp.package && imp.names.is_none() && imp.path.len() == 1 && imp.path[0].name == "ui" {
                let name = imp.alias.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "ui".to_string());
                return Some(format!("{}.", name));
            }
        }
    }
    None
}

/// Whether a type names `ui.Component` (or `Component` inside `ui`).
fn names(t: &ast::TypeExpr, prefix: &str, name: &str) -> bool {
    match t {
        ast::TypeExpr::Qualified(m, n, args, _) => args.is_empty() && n.name == name && prefix == format!("{}.", m.name),
        ast::TypeExpr::Named { name: n, args, .. } => args.is_empty() && prefix.is_empty() && n.name == name,
        _ => false,
    }
}

/// `ui.Event<T>` (or `Event<T>` inside `ui`): `Some(None)` for `Event<void>`, `Some(Some(T))`
/// for another `T`.
fn event_arg<'t>(t: &'t ast::TypeExpr, prefix: &str) -> Option<Option<&'t ast::TypeExpr>> {
    let args = match t {
        ast::TypeExpr::Qualified(m, n, args, _) if n.name == "Event" && prefix == format!("{}.", m.name) => args,
        ast::TypeExpr::Named { name, args, .. } if name.name == "Event" && prefix.is_empty() => args,
        _ => return None,
    };
    match args.as_slice() {
        [ast::TypeExpr::Void(_)] => Some(None),
        [t] => Some(Some(t)),
        _ => None,
    }
}

/// Whether a struct implements `ui.Component`, for a module whose name for `ui` is `prefix`.
pub fn is_component(s: &ast::StructDecl, prefix: &str) -> bool {
    s.implements.iter().any(|t| names(t, prefix, "Component"))
}

/// Writes the methods of every component type of every module into its struct.
pub fn write_methods(src: &mut Source, mods: &mut [Module], diags: &mut Vec<Diagnostic>) {
    for i in 0..mods.len() {
        let Some(prefix) = ui_prefix(&mods[i]) else { continue };
        let mut text = String::new();
        let mut targets = vec![];
        for (j, item) in mods[i].ast.items.iter().enumerate() {
            let ast::Item::Struct(s) = item else { continue };
            // A generic component is refused by the checker, which says why.
            if !is_component(s, &prefix) || !s.generics.is_empty() {
                continue;
            }
            let name = &s.name.name;
            let kind = if mods[i].name.is_empty() { name.clone() } else { format!("{}.{}", mods[i].name, name) };
            let mut props = vec![];
            let mut events = vec![];
            let mut evented: Vec<String> = vec![];
            for f in &s.fields {
                if !f.attrs.iter().any(|a| a.name == "state") {
                    props.push(f.name.name.clone());
                }
                if let Some(arg) = event_arg(&f.ty, &prefix) {
                    evented.push(f.name.name.clone());
                    let call = match arg {
                        None => format!("{}ui_log_void(log, \"{}\")", prefix, f.name.name),
                        Some(t) => {
                            let span = t.span();
                            format!("{}ui_log<{}>(log, \"{}\")", prefix, &src.text[span.lo as usize..span.hi as usize], f.name.name)
                        }
                    };
                    events.push(format!("        self.{} = {}\n", f.name.name, call));
                }
            }
            text.push_str(&format!("struct {} {{\n", name));
            text.push_str(&format!(
                "    fn ui_instance(own self): {p}Mounted {{\n        return {p}ui_mount(self, \"{k}\", {n}.view, {n}.ui_props, {n}.ui_listen, {n}.ui_same)\n    }}\n\n",
                p = prefix,
                k = kind,
                n = name
            ));
            text.push_str(&format!("    fn ui_props(mut self, own fresh: {}) {{\n", name));
            if props.is_empty() {
                text.push_str("        _ = fresh\n");
            }
            for p in &props {
                text.push_str(&format!("        self.{} = fresh.{}\n", p, p));
            }
            text.push_str("    }\n\n");
            // Whether a new value's props are those this one has, so that its view need not be
            // built again: never with `@memo(false)`.
            let memo = !s.attrs.iter().any(|a| a.name == "memo" && a.arg.as_deref().map(str::trim) == Some("false"));
            text.push_str(&format!("    fn ui_same(self, other: {}): bool {{\n", name));
            if !memo {
                text.push_str("        _ = other\n        return false\n");
            } else if props.iter().all(|p| evented.contains(p)) {
                text.push_str("        _ = other\n        return true\n");
            } else {
                // An event is a new function each build, which the framework gives the kept
                // component whether or not the rest changed: it does not count.
                let all: Vec<String> = props.iter().filter(|p| !evented.contains(p)).map(|p| format!("__same_props(self.{}, other.{})", p, p)).collect();
                text.push_str(&format!("        return {}\n", all.join(" && ")));
            }
            text.push_str("    }\n\n");
            text.push_str(&format!("    fn ui_listen(mut self, log: shared mut {}EventLog) {{\n", prefix));
            if events.is_empty() {
                text.push_str("        _ = log\n");
            }
            for e in &events {
                text.push_str(e);
            }
            text.push_str("    }\n}\n\n");
            targets.push(j);
        }
        if targets.is_empty() {
            continue;
        }
        let path = format!("<components of {}>", if mods[i].name.is_empty() { src.files[0].path.clone() } else { mods[i].name.clone() });
        let (lo, hi) = src.add_file(path, &text);
        let (prog, errors) = crate::parser::parse_recovering(&src.text, lo, hi);
        diags.extend(errors);
        mods[i].generated.push(lo as u32);
        let mut written = prog.items.into_iter();
        for j in targets {
            let Some(ast::Item::Struct(g)) = written.next() else { break };
            if let ast::Item::Struct(s) = &mut mods[i].ast.items[j] {
                s.methods.extend(g.methods);
            }
        }
    }
}
