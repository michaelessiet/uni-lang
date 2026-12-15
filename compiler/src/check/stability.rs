//! `@deprecated`, `@experimental` and editions (docs/stability.md): what may change, said
//! where it is declared and warned about where it is used.
//!
//! - `@deprecated("message")` on a function, method, struct, enum, interface, type alias,
//!   field, variant or constant: each use in another file is W0002, with the message and the
//!   declaration. `@deprecated("message", replace: "name")` adds a safe fix that writes the
//!   other name, which must be declared beside it.
//! - `@experimental` on the same kinds of items, and the standard library modules in
//!   `modules::EXPERIMENTAL_MODULES` as a whole: each use (each import, for a module) is W0003,
//!   unless the package turns on `[features] experimental = true` or the file imports the
//!   module as `@experimental import name`.
//! - A package in edition `next` gets W0004.

use super::*;
use crate::edition::Edition;

/// The attributes that say what may change, which any declaration may carry.
pub(super) const STABILITY_ATTRS: &[&str] = &["deprecated", "experimental"];

impl<'a> Checker<'a> {
    /// The edition of the code at `span`: that of the package its file belongs to.
    #[allow(dead_code)]
    pub(super) fn edition_at(&self, span: Span) -> Edition {
        self.module_settings.get(self.module_at(span)).map(|s| s.edition).unwrap_or(crate::edition::NEWEST)
    }

    /// Before anything is declared: which files accept which modules' experimental items
    /// (`@experimental import name`), the attributes on imports, the imports of experimental
    /// standard library modules, and the warning of edition `next`.
    pub(super) fn stability_imports(&mut self, mods: &'a [crate::modules::Module]) {
        let mut next_roots = HashSet::new();
        for (m, module) in mods.iter().enumerate() {
            let in_std = module.root.as_os_str() == "<std>";
            if module.settings.edition == Edition::Next && !in_std && next_roots.insert(module.root.clone()) {
                let base = mods[m].ast.items.first().map(|i| self.src.files[self.src.file_index(item_span(i).lo)].base).unwrap_or(0);
                self.warn(Diagnostic::warning(
                    "W0004",
                    "this package is in edition `next`, which may still change",
                    Span::empty_at(base as u32),
                    "`edition = \"next\"` in uni.toml tries the changes planned for the next edition",
                ));
            }
            for item in &module.ast.items {
                let ast::Item::Import(imp) = item else { continue };
                let mut accepts = false;
                for a in &imp.attrs {
                    if a.name != "experimental" {
                        self.err(Diagnostic::new("E0006", format!("unknown attribute `@{}` on an import", a.name), a.span, "an import may only be `@experimental`"));
                    } else if a.arg.is_some() {
                        self.err(Diagnostic::new("E0006", "`@experimental` takes no argument", a.span, "write `@experimental`"));
                    } else {
                        accepts = true;
                    }
                }
                let target = module.links.get(&imp.span.lo).copied();
                if accepts {
                    if let Some(t) = target {
                        self.experimental_imports.insert((m, t));
                    }
                }
                // A standard library module that is experimental as a whole warns at its import.
                let name = imp.path.first().map(|p| p.name.as_str()).unwrap_or("");
                let is_std = !imp.package && imp.path.len() == 1 && imp.c_header.is_none();
                if is_std && crate::modules::EXPERIMENTAL_MODULES.contains(&name) && !accepts && !module.settings.experimental && !in_std {
                    let d = Diagnostic::warning(
                        "W0003",
                        format!("module `{}` is experimental: its API may change in a minor release", name),
                        imp.span,
                        "experimental module",
                    )
                    .suggestion(format!("accept it here: write `@experimental import {}`", name), vec![edit(Span::empty_at(imp.span.lo), "@experimental ")]);
                    self.warn(d);
                }
            }
        }
    }

    /// The problem with a `@deprecated` or `@experimental` attribute's arguments, if any.
    fn stability_attr_error(&self, a: &ast::Attr) -> Option<Diagnostic> {
        match a.name.as_str() {
            "experimental" if a.arg.is_some() => Some(Diagnostic::new("E0006", "`@experimental` takes no argument", a.span, "write `@experimental`")),
            "deprecated" => {
                let usage = "write `@deprecated(\"what to use instead\")`, with `replace: \"name\"` after it when another name does the same";
                let Some(args) = &a.args else { return Some(Diagnostic::new("E0006", "`@deprecated` takes a message in quotes", a.span, usage)) };
                if a.str_arg(0).is_none() || args.iter().filter(|x| x.name.is_none()).count() != 1 {
                    let msg = if args.iter().any(|x| matches!(x.value, ast::AttrValue::Str(_, false))) { "the message of `@deprecated` is fixed text, with no `{...}`" } else { "`@deprecated` takes one message in quotes" };
                    return Some(Diagnostic::new("E0006", msg, a.span, usage));
                }
                for x in args {
                    if let Some(n) = &x.name {
                        if n.name != "replace" {
                            return Some(Diagnostic::new("E0006", format!("`@deprecated` has no argument `{}`", n.name), n.span, "it takes a message and `replace: \"name\"`"));
                        }
                        match &x.value {
                            ast::AttrValue::Str(s, true) if is_name(s) => {}
                            _ => return Some(Diagnostic::new("E0006", "`replace` takes the name to use instead, in quotes", x.span, "as in `replace: \"fetch\"`")),
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Checks the attributes of every declaration but functions (which `push_fn` checks), and
    /// the `replace` names of `@deprecated`. Run once everything is declared.
    pub(super) fn check_stability_attrs(&mut self, progs: &[&'a ast::Program]) {
        for (m, p) in progs.iter().enumerate() {
            self.enter(m);
            for item in &p.items {
                match item {
                    ast::Item::Fn(f) => self.stability_attrs_of(&f.attrs, "function", None, &|c: &Self, n: &str| matches!(c.own_items[m].get(n), Some((Sym::Fn(_), _, _)))),
                    ast::Item::Struct(s) => {
                        self.stability_attrs_of(&s.attrs, "struct", Some(STABILITY_ATTRS), &|c: &Self, n: &str| c.is_type_here(m, n));
                        for f in &s.fields {
                            self.stability_attrs_of(&f.attrs, "field", Some(STABILITY_ATTRS), &|_: &Self, n: &str| s.fields.iter().any(|g| g.name.name == n));
                        }
                        for f in &s.methods {
                            self.stability_attrs_of(&f.attrs, "method", None, &|_: &Self, n: &str| s.methods.iter().any(|g| g.name.name == n));
                        }
                    }
                    ast::Item::Enum(e) => {
                        self.stability_attrs_of(&e.attrs, "enum", Some(STABILITY_ATTRS), &|c: &Self, n: &str| c.is_type_here(m, n));
                        for v in &e.variants {
                            self.stability_attrs_of(&v.attrs, "variant", Some(STABILITY_ATTRS), &|_: &Self, n: &str| e.variants.iter().any(|w| w.name.name == n));
                        }
                        for f in &e.methods {
                            self.stability_attrs_of(&f.attrs, "method", None, &|_: &Self, n: &str| e.methods.iter().any(|g| g.name.name == n));
                        }
                    }
                    ast::Item::Const(k) => self.stability_attrs_of(&k.attrs, "constant", Some(STABILITY_ATTRS), &|c: &Self, n: &str| matches!(c.own_items[m].get(n), Some((Sym::Const(_), _, _)))),
                    ast::Item::Interface(i) => self.stability_attrs_of(&i.attrs, "interface", Some(STABILITY_ATTRS), &|c: &Self, n: &str| c.is_type_here(m, n)),
                    ast::Item::Alias(t) => self.stability_attrs_of(&t.attrs, "type", Some(STABILITY_ATTRS), &|c: &Self, n: &str| c.is_type_here(m, n)),
                    _ => {}
                }
            }
        }
        self.enter(0);
    }

    fn is_type_here(&self, m: usize, n: &str) -> bool {
        matches!(self.own_items[m].get(n), Some((Sym::Struct(_) | Sym::Enum(_) | Sym::Iface(_) | Sym::Alias(_), _, _)))
    }

    /// With `only` set, any other attribute is E0006; functions check their other attributes
    /// themselves. `exists` says whether a name could replace this declaration.
    fn stability_attrs_of(&mut self, attrs: &[ast::Attr], what: &str, only: Option<&[&str]>, exists: &dyn Fn(&Self, &str) -> bool) {
        for a in attrs {
            if !STABILITY_ATTRS.contains(&a.name.as_str()) {
                // `@state` on a field is checked with components (`components.rs`).
                if what == "field" && a.name == "state" {
                    continue;
                }
                // `@memo(false)` on a component: its view is built whenever its parent's is.
                if what == "struct" && a.name == "memo" {
                    if a.arg.as_deref().map(str::trim) != Some("false") {
                        self.err(Diagnostic::new("E0006", "`@memo` takes `false`, as in `@memo(false)`", a.span, "a component keeps its view when its props did not change, unless it is `@memo(false)`"));
                    }
                    continue;
                }
                if only.is_some() {
                    self.err(Diagnostic::new("E0006", format!("unknown attribute `@{}` on a {}", a.name, what), a.span, if what == "field" { "a field may be `@deprecated(\"...\")`, `@experimental`, and `@state` in a component".to_string() } else { if what == "struct" { "a struct may be `@deprecated(\"...\")`, `@experimental`, and `@memo(false)` if it is a component".to_string() } else { format!("a {} may be `@deprecated(\"...\")` and `@experimental`", what) } }));
                }
                continue;
            }
            if let Some(d) = self.stability_attr_error(a) {
                self.err(d);
                continue;
            }
            if let Some((name, span)) = a.named_str("replace") {
                if !exists(self, name) {
                    self.err(Diagnostic::new("E0006", format!("`replace` names `{}`, which is not declared beside this {}", name, what), span, format!("`uni fix` would write `{}` at each use", name)));
                }
            }
        }
    }

    /// The attributes, the declared name and a word for what it is, for a symbol whose uses
    /// may warn.
    fn stability_of(&self, sym: Sym) -> Option<(&'a [ast::Attr], &'a ast::Ident, &'static str)> {
        Some(match sym {
            Sym::Fn(f) => {
                let d = self.fns[f].decl?;
                (&d.attrs, &d.name, if self.fns[f].owner.is_some() { "method" } else { "function" })
            }
            Sym::Struct(id) => (&self.structs[id].decl.attrs, &self.structs[id].decl.name, "struct"),
            Sym::Enum(id) => (&self.enums[id].decl.attrs, &self.enums[id].decl.name, "enum"),
            Sym::Const(c) => (&self.consts[c].decl.attrs, &self.consts[c].decl.name, "constant"),
            Sym::Iface(i) => (&self.ifaces[i].decl.attrs, &self.ifaces[i].decl.name, "interface"),
            Sym::Alias(t) => (&self.aliases[t].0.attrs, &self.aliases[t].0.name, "type"),
            Sym::Field(sid, fi) => {
                let name = &self.structs[sid].fields.get(fi)?.name;
                let f = self.structs[sid].decl.fields.iter().find(|f| &f.name.name == name)?;
                (&f.attrs, &f.name, "field")
            }
            Sym::Variant(eid, vi) => {
                let v = self.enums[eid].decl.variants.get(vi)?;
                (&v.attrs, &v.name, "variant")
            }
            _ => return None,
        })
    }

    /// The `@deprecated(...)` and `@experimental` lines of a declaration, for hover.
    pub(super) fn stability_marks(&self, sym: Sym) -> String {
        let Some((attrs, _, _)) = self.stability_of(sym) else { return String::new() };
        let mut out = String::new();
        for a in attrs.iter().filter(|a| STABILITY_ATTRS.contains(&a.name.as_str())) {
            match &a.arg {
                Some(arg) => out.push_str(&format!("@{}({})\n", a.name, arg)),
                None => out.push_str(&format!("@{}\n", a.name)),
            }
        }
        out
    }

    /// Whether `sym` is marked `@deprecated`, for editors.
    pub(super) fn is_deprecated(&self, sym: Sym) -> bool {
        self.stability_of(sym).is_some_and(|(attrs, _, _)| attrs.iter().any(|a| a.name == "deprecated"))
    }

    /// A use of `sym` at `span`: W0002 if it is deprecated, W0003 if it is experimental and
    /// not accepted here. Uses in the declaring file never warn, so an item's own code and
    /// tests can keep using it.
    pub(super) fn check_stability(&mut self, sym: Sym, span: Span) {
        let Some((attrs, name, what)) = self.stability_of(sym) else { return };
        if attrs.is_empty() {
            return;
        }
        let use_file = self.src.file_index(span.lo);
        let decl_file = self.src.file_index(name.span.lo);
        if use_file == decl_file || self.src.files[use_file].path.starts_with("<std>") {
            return;
        }
        for a in attrs {
            match a.name.as_str() {
                "deprecated" => {
                    let message = a.str_arg(0).unwrap_or("");
                    let mut d = Diagnostic::warning("W0002", format!("{} `{}` is deprecated: {}", what, name.name, message), span, "deprecated").related(name.span, "deprecated here");
                    if let Some((new, _)) = a.named_str("replace") {
                        // The use may be written `module.name`: only the name changes.
                        let text = self.src.slice(span);
                        if text.ends_with(name.name.as_str()) {
                            let at = Span { lo: span.hi - name.name.len() as u32, hi: span.hi };
                            d = d.fix(format!("use `{}` instead", new), vec![edit(at, new)]);
                        }
                    }
                    self.warn(d);
                }
                "experimental" => {
                    let use_module = self.file_module.get(use_file).copied().unwrap_or(0);
                    let decl_module = self.file_module.get(decl_file).copied().unwrap_or(0);
                    let accepted = self.module_settings.get(use_module).is_some_and(|s| s.experimental) || self.experimental_imports.contains(&(use_module, decl_module));
                    if accepted {
                        continue;
                    }
                    let mut d = Diagnostic::warning("W0003", format!("{} `{}` is experimental: it may change in a minor release", what, name.name), span, "experimental").related(name.span, "marked `@experimental` here");
                    // The import of the declaring module in this file, to accept it there.
                    let import = self.module_links.get(use_module).and_then(|l| l.iter().filter(|(_, &t)| t == decl_module).map(|(&lo, _)| lo).min());
                    if let Some(lo) = import {
                        let module = self.module_names.get(decl_module).cloned().unwrap_or_default();
                        d = d.suggestion(format!("accept it: write `@experimental import {}`", module), vec![edit(Span::empty_at(lo), "@experimental ")]);
                    }
                    self.warn(d);
                }
                _ => {}
            }
        }
    }
}

/// Whether `s` is a name that `replace` could write.
fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}
