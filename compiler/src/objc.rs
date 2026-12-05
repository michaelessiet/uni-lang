//! Objective-C classes (docs/proposals/ui.md, section 5.3): `extern objc class` declares a class
//! the runtime has, `objc class` defines one in Uni. Both are written out here as ordinary Uni,
//! over the `__objc` intrinsic (`check.rs`, `objc_intrinsic`), before the program is checked,
//! the way `components.rs` writes the methods of components.
//!
//! A class `NSView` becomes a struct holding one strong reference, `objc_id`: dropping it
//! releases the object and copying it retains it. Its methods send their selectors: a method
//! with no parameters sends its name, and one with parameters a colon for each part of its name
//! split at `_` (`addSubview_positioned_relativeTo` is `addSubview:positioned:relativeTo:`), or
//! one colon after the whole name when it has a single parameter; `@selector("...")` says it
//! otherwise. A method without `self` is sent to the class. Objects are passed borrowed;
//! results of the `alloc`, `new`, `copy`, `mutableCopy` and `init` families are owned, and
//! others are retained, so every object in Uni is owned. `init` methods take `own self`. A result
//! that is not optional and comes back `nil` stops the program.
//!
//! A class inherits the methods its ancestors declare in the same module (and an `alloc`,
//! `new` or `init` of an ancestor's returns the class itself), and has `as_NSResponder()` and
//! so on for each ancestor, which give another reference to the same object as that class.
//!
//! A defined class keeps its fields in a struct `ObjcFields_Name`, behind one instance variable of
//! the object, made by `Name.new(fields)` and dropped in a `dealloc` written here. Its methods
//! with `self` are the methods of that struct (with `mut self`, since Objective-C may call them
//! while another runs), registered with the runtime when the class is first used, when what they
//! take and return can cross to Objective-C; `self.object()` is the object. `Name` forwards each
//! of them, so Uni calls them too.

use crate::ast;
use crate::diag::Diagnostic;
use crate::modules::Module;
use crate::source::Source;
use std::collections::HashMap;

/// Where a class is declared: its module and its index among that module's items.
#[derive(Clone, Copy)]
struct At {
    module: usize,
    item: usize,
}

struct Classes<'a> {
    mods: &'a [Module],
    text: &'a str,
    by_name: HashMap<(usize, String), At>,
}

impl<'a> Classes<'a> {
    fn decl(&self, at: At) -> &'a ast::StructDecl {
        match &self.mods[at.module].ast.items[at.item] {
            ast::Item::Struct(s) => s,
            _ => unreachable!(),
        }
    }

    fn slice(&self, span: crate::source::Span) -> &'a str {
        &self.text[span.lo as usize..span.hi as usize]
    }

    /// The module that `alias` names in module `m`, by its imports.
    fn module_of_alias(&self, m: usize, alias: &str) -> Option<usize> {
        for item in &self.mods[m].ast.items {
            let ast::Item::Import(imp) = item else { continue };
            if imp.c_header.is_some() || imp.names.is_some() {
                continue;
            }
            let name = imp.alias.as_ref().map(|a| a.name.as_str()).or(imp.path.last().map(|p| p.name.as_str()));
            if name == Some(alias) {
                return self.mods[m].links.get(&imp.span.lo).copied();
            }
        }
        None
    }

    /// How module `m` names module `k`: `""` for itself, or the name it imports it by.
    fn alias_for(&self, m: usize, k: usize) -> Option<String> {
        if m == k {
            return Some(String::new());
        }
        for item in &self.mods[m].ast.items {
            let ast::Item::Import(imp) = item else { continue };
            if imp.c_header.is_some() || imp.names.is_some() {
                continue;
            }
            if self.mods[m].links.get(&imp.span.lo) == Some(&k) {
                return imp.alias.as_ref().map(|a| a.name.clone()).or(imp.path.last().map(|p| p.name.clone()));
            }
        }
        None
    }

    /// The class a type written in module `m` names, if it names one.
    fn class_of(&self, m: usize, t: &ast::TypeExpr) -> Option<At> {
        match t {
            ast::TypeExpr::Named { name, args, .. } if args.is_empty() => self.by_name.get(&(m, name.name.clone())).copied(),
            ast::TypeExpr::Qualified(alias, name, args, _) if args.is_empty() => {
                let k = self.module_of_alias(m, &alias.name)?;
                self.by_name.get(&(k, name.name.clone())).copied()
            }
            _ => None,
        }
    }

    /// The class's ancestors, nearest first, as far as they are declared.
    fn ancestors(&self, at: At) -> Vec<At> {
        let mut out = vec![];
        let mut cur = at;
        while let Some(sup) = self.decl(cur).objc.as_ref().and_then(|o| o.supers.first()) {
            let Some(next) = self.class_of(cur.module, sup) else { break };
            if out.iter().any(|a: &At| a.module == next.module && a.item == next.item) || (next.module == at.module && next.item == at.item) {
                break;
            }
            out.push(next);
            cur = next;
        }
        out
    }

    /// How module `m` writes the class at `at`, if it can name it.
    fn name_in(&self, m: usize, at: At) -> Option<String> {
        let name = &self.decl(at).name.name;
        let alias = self.alias_for(m, at.module)?;
        Some(if alias.is_empty() { name.clone() } else { format!("{}.{}", alias, name) })
    }

    /// What a value of this type is across the boundary.
    fn kind(&self, m: usize, t: &ast::TypeExpr) -> Kind {
        if let Some(at) = self.class_of(m, t) {
            return Kind::Object(at, false);
        }
        if let ast::TypeExpr::Optional(inner, _) = t {
            if let Some(at) = self.class_of(m, inner) {
                return Kind::Object(at, true);
            }
            return Kind::No;
        }
        match t {
            ast::TypeExpr::Void(_) => Kind::Plain("v".into()),
            ast::TypeExpr::Ptr(inner, _) => {
                let to_bytes = matches!(&**inner, ast::TypeExpr::Named { name, .. } if name.name == "u8");
                Kind::Plain(if to_bytes { "*".into() } else { "^v".into() })
            }
            ast::TypeExpr::CFn(..) => Kind::Plain("^?".into()),
            ast::TypeExpr::Named { name, args, .. } if args.is_empty() => {
                let e = match name.name.as_str() {
                    "bool" => "B",
                    "i8" => "c",
                    "i16" => "s",
                    "i32" => "i",
                    "i64" => "q",
                    "u8" => "C",
                    "u16" => "S",
                    "u32" => "I",
                    "u64" => "Q",
                    "f32" => "f",
                    "f64" => "d",
                    _ => return self.struct_kind(m, &name.name),
                };
                Kind::Plain(e.into())
            }
            ast::TypeExpr::Qualified(alias, name, args, _) if args.is_empty() => {
                if let Some(k) = self.module_of_alias(m, &alias.name) {
                    return self.struct_kind(k, &name.name);
                }
                // A C header's struct.
                Kind::Plain(format!("{{{}=}}", name.name))
            }
            _ => Kind::No,
        }
    }

    /// An `extern struct` of module `m`, encoded with its fields.
    fn struct_kind(&self, m: usize, name: &str) -> Kind {
        for item in &self.mods[m].ast.items {
            if let ast::Item::Struct(s) = item {
                if s.name.name == name && s.is_extern && s.objc.is_none() {
                    let mut enc = format!("{{{}=", name);
                    for f in &s.fields {
                        match self.kind(m, &f.ty) {
                            Kind::Plain(e) => enc.push_str(&e),
                            _ => return Kind::No,
                        }
                    }
                    enc.push('}');
                    return Kind::Plain(enc);
                }
            }
        }
        Kind::No
    }
}

enum Kind {
    /// A number, `bool`, pointer or C struct, passed as it is, with its type encoding.
    Plain(String),
    /// An object of a class, optional or not.
    Object(At, bool),
    /// What cannot cross to Objective-C.
    No,
}

/// The selector of a method: `@selector("...")`, or from its name.
fn selector(f: &ast::FnDecl) -> Result<String, String> {
    if let Some(a) = f.attrs.iter().find(|a| a.name == "selector") {
        let arg = a.arg.as_deref().unwrap_or("").trim();
        let sel = arg.trim_matches('"');
        if sel.is_empty() || !arg.starts_with('"') {
            return Err("`@selector` takes the selector as a string, as in `@selector(\"keyDown:\")`".into());
        }
        return Ok(sel.to_string());
    }
    let n = f.params.iter().filter(|p| !p.is_self).count();
    let name = &f.name.name;
    if n == 0 {
        return Ok(name.clone());
    }
    let parts: Vec<&str> = name.split('_').collect();
    if parts.len() == n && parts.iter().all(|p| !p.is_empty()) {
        return Ok(parts.iter().map(|p| format!("{}:", p)).collect());
    }
    if n == 1 {
        return Ok(format!("{}:", name));
    }
    Err(format!("`{}` has {} parameters but its name has {} parts split at `_`; say its selector with `@selector(\"...\")`", name, n, parts.len()))
}

/// Whether a selector's method returns an object the caller owns (Cocoa's method families).
fn owned_family(sel: &str) -> bool {
    let first = sel.split(':').next().unwrap_or("");
    let first = first.trim_start_matches('_');
    ["alloc", "new", "copy", "mutableCopy", "init"].iter().any(|fam| {
        first.starts_with(fam) && first[fam.len()..].chars().next().map_or(true, |c| !c.is_ascii_lowercase())
    })
}

fn is_init(sel: &str) -> bool {
    let first = sel.split(':').next().unwrap_or("").trim_start_matches('_');
    first.starts_with("init") && first[4..].chars().next().map_or(true, |c| !c.is_ascii_lowercase())
}

/// Method names the written struct uses itself.
const RESERVED: &[&str] = &["drop", "copy", "raw", "from_raw", "from_owned", "objc_class"];

/// And those of a defined class.
const RESERVED_DEFINED: &[&str] = &["drop", "copy", "raw", "from_raw", "from_owned", "objc_class", "new", "object"];

pub fn write_classes(src: &mut Source, mods: &mut [Module], diags: &mut Vec<Diagnostic>) {
    let mut by_name = HashMap::new();
    let mut any = false;
    for (m, module) in mods.iter().enumerate() {
        for (i, item) in module.ast.items.iter().enumerate() {
            if let ast::Item::Struct(s) = item {
                if s.objc.is_some() {
                    by_name.insert((m, s.name.name.clone()), At { module: m, item: i });
                    any = true;
                }
            }
        }
    }
    if !any {
        return;
    }
    let mut written: Vec<(usize, String, Vec<(usize, Option<ast::StructDecl>)>)> = vec![];
    {
        let cs = Classes { mods, text: &src.text, by_name };
        for m in 0..mods.len() {
            let mut text = String::new();
            let mut targets = vec![];
            for (i, item) in mods[m].ast.items.iter().enumerate() {
                let ast::Item::Struct(s) = item else { continue };
                if s.objc.is_none() {
                    continue;
                }
                let at = At { module: m, item: i };
                let user = write_class(&cs, at, &mut text, diags);
                targets.push((i, user));
            }
            if !targets.is_empty() {
                written.push((m, text, targets));
            }
        }
    }
    for (m, text, targets) in written {
        let path = format!("<objc classes of {}>", if mods[m].name.is_empty() { src.files[0].path.clone() } else { mods[m].name.clone() });
        let (lo, hi) = src.add_file(path, &text);
        let (prog, errors) = crate::parser::parse_recovering(&src.text, lo, hi);
        diags.extend(errors);
        mods[m].generated.push(lo as u32);
        // Each class wrote its struct, its fields' struct, then its functions: the structs are
        // found by name, since the classes before them wrote functions too.
        let mut items: Vec<Option<ast::Item>> = prog.items.into_iter().map(Some).collect();
        let mut take_struct = |name: &str| -> Option<ast::StructDecl> {
            let k = items.iter().position(|it| matches!(it, Some(ast::Item::Struct(s)) if s.name.name == name))?;
            match items[k].take() {
                Some(ast::Item::Struct(s)) => Some(s),
                _ => None,
            }
        };
        for (i, user) in targets {
            let ast::Item::Struct(orig) = &mods[m].ast.items[i] else { continue };
            let Some(mut wrapper) = take_struct(&orig.name.name) else { break };
            wrapper.doc = orig.doc.clone();
            wrapper.attrs = orig.attrs.iter().filter(|a| a.name != "framework").cloned().collect();
            wrapper.name.span = orig.name.span;
            let fields_struct = if let Some(user) = user {
                take_struct(&format!("ObjcFields_{}", wrapper.name.name)).map(|mut f| {
                    f.fields.extend(user.fields);
                    f.methods.extend(user.methods);
                    f
                })
            } else {
                None
            };
            mods[m].ast.items[i] = ast::Item::Struct(wrapper);
            if let Some(f) = fields_struct {
                mods[m].ast.items.push(ast::Item::Struct(f));
            }
        }
        mods[m].ast.items.extend(items.into_iter().flatten());
    }
}

/// Writes the struct for the class at `at` (and, for a defined class, its fields' struct,
/// whose fields and methods the user's declaration gives, returned to be added after parsing,
/// then its functions).
fn write_class(cs: &Classes, at: At, out: &mut String, diags: &mut Vec<Diagnostic>) -> Option<ast::StructDecl> {
    let s = cs.decl(at);
    let o = s.objc.as_ref().unwrap();
    let name = &s.name.name;
    let m = at.module;
    let mut err = |code: &'static str, msg: String, span: crate::source::Span, label: &str| diags.push(Diagnostic::new(code, msg, span, label));
    if !s.generics.is_empty() {
        err("E0605", format!("the Objective-C class `{}` cannot be generic", name), s.name.span, "Objective-C classes take no type parameters");
    }
    if o.is_extern && !s.fields.is_empty() {
        err("E0605", format!("the `extern objc class` `{}` cannot have fields", name), s.fields[0].name.span, "the runtime holds its state; declare its methods");
    }
    let ancestors = cs.ancestors(at);
    if let Some(sup) = o.supers.first() {
        match cs.class_of(m, sup) {
            None => err("E0101", format!("`{}` is not an Objective-C class", cs.slice(sup.span())), sup.span(), "declare it with `extern objc class` first"),
            // Its fields would need the superclass's too.
            Some(c) if !cs.decl(c).objc.as_ref().unwrap().is_extern => {
                err("E0101", format!("`{}` is defined in Uni, so it cannot be subclassed", cs.slice(sup.span())), sup.span(), "the superclass is an `extern objc class`")
            }
            _ => {}
        }
    } else if !o.is_extern {
        err("E0101", format!("the class `{}` needs a superclass", name), o.span, "as in `objc class Name: apple.NSObject`");
    }

    out.push_str(&format!("struct {} {{\n    objc_id: *void\n\n", name));
    out.push_str("    fn drop(mut self) {\n        unsafe {\n            __objc<void>(c\"rt:objc_release\", self.objc_id)\n        }\n    }\n\n");
    out.push_str(&format!(
        "    pub fn copy(self): {n} {{\n        unsafe {{\n            return {n} {{ objc_id: __objc<*void>(c\"rt:objc_retain\", self.objc_id) }}\n        }}\n    }}\n\n",
        n = name
    ));
    out.push_str("    /// The object, as the runtime's `id`; the struct keeps its reference.\n    pub fn raw(self): *void {\n        return self.objc_id\n    }\n\n");
    out.push_str(&format!(
        "    /// The object at `id`, retained: a reference of its own, which `id` must be.\n    pub unsafe fn from_raw(id: *void): {n} {{\n        return {n} {{ objc_id: __objc<*void>(c\"rt:objc_retain\", id) }}\n    }}\n\n",
        n = name
    ));
    out.push_str(&format!(
        "    /// The object at `id`, whose reference the caller owned and gives to the result.\n    pub unsafe fn from_owned(id: *void): {n} {{\n        return {n} {{ objc_id: id }}\n    }}\n\n",
        n = name
    ));
    if o.is_extern {
        // `@framework("AppKit")`: the framework the class is in, linked when the class is used.
        let framework = s.attrs.iter().find(|a| a.name == "framework").and_then(|a| a.arg.as_deref()).map(|a| format!("@{}", a.trim().trim_matches('"'))).unwrap_or_default();
        out.push_str(&format!(
            "    /// The class object.\n    pub fn objc_class(): *void {{\n        unsafe {{\n            return __objc<*void>(c\"class:{}{}\")\n        }}\n    }}\n\n",
            name, framework
        ));
    } else {
        out.push_str(&format!("    /// The class object, registered with the runtime the first time.\n    pub fn objc_class(): *void {{\n        return __{}_register()\n    }}\n\n", name));
    }
    for a in &ancestors {
        let Some(an) = cs.name_in(m, *a) else { break };
        let short = &cs.decl(*a).name.name;
        out.push_str(&format!(
            "    /// The same object, as a `{short}`.\n    pub fn as_{short}(self): {an} {{\n        unsafe {{\n            return {an}.from_raw(self.objc_id)\n        }}\n    }}\n\n"
        ));
    }

    if o.is_extern {
        let mut seen: Vec<String> = vec![];
        let mut sources: Vec<(At, &ast::FnDecl)> = s.methods.iter().map(|f| (at, f)).collect();
        for a in &ancestors {
            if a.module != m {
                break;
            }
            sources.extend(cs.decl(*a).methods.iter().map(|f| (*a, f)));
        }
        for (from, f) in sources {
            if seen.contains(&f.name.name) {
                continue;
            }
            seen.push(f.name.name.clone());
            if from.item == at.item && RESERVED.contains(&f.name.name.as_str()) {
                err("E0112", format!("`{}` is a method every Objective-C class has in Uni", f.name.name), f.name.span, "name it otherwise and say its selector with `@selector(\"...\")`");
                continue;
            }
            if RESERVED.contains(&f.name.name.as_str()) {
                continue;
            }
            write_send(cs, at, from, f, out, &mut err);
        }
        out.push_str("}\n\n");
        return None;
    }

    // A defined class.
    let mut user = s.clone();
    user.objc = None;
    let mut registered: Vec<(String, String, String)> = vec![];
    for f in &mut user.methods {
        f.attrs.retain(|a| a.name != "selector");
        if let Some(p) = f.params.iter_mut().find(|p| p.is_self) {
            p.mode = ast::ParamMode::Mut;
        }
    }
    for f in &s.methods {
        if RESERVED_DEFINED.contains(&f.name.name.as_str()) {
            err("E0112", format!("`{}` is a method every Objective-C class has in Uni", f.name.name), f.name.span, "name it otherwise and say its selector with `@selector(\"...\")`");
            continue;
        }
        write_forward(cs, at, f, out);
        if let Some(r) = write_imp_plan(cs, at, f, &mut err) {
            registered.push(r);
        }
    }
    out.push_str(&format!(
        "    /// A new object with these fields, made with `init`.\n    pub fn new({}): {} {{\n        unsafe {{\n            const cls = {}.objc_class()\n            const obj = __objc<*void>(c\"send:alloc\", cls)\n            const fields = alloc<ObjcFields_{}>(1)\n            fields.* = ObjcFields_{} {{ objc_self: obj{} }}\n            __objc<void>(c\"set_fields:{}\", obj, cls, fields)\n            const done = __objc<*void>(c\"send:init\", obj)\n            if done == null {{\n                panic(\"`init` of the Objective-C class {} returned nil\")\n            }}\n            return {}.from_owned(done)\n        }}\n    }}\n",
        s.fields.iter().map(|f| {
            let mut p = format!("own {}: {}", f.name.name, cs.slice(f.ty.span()));
            if let Some(d) = &f.default {
                p.push_str(&format!(" = {}", cs.slice(d.span)));
            }
            p
        }).collect::<Vec<_>>().join(", "),
        name, name, name, name,
        s.fields.iter().map(|f| format!(", {n}: {n}", n = f.name.name)).collect::<String>(),
        name, name, name
    ));
    out.push_str("}\n\n");

    // The fields' struct; the user's fields and methods are added after parsing.
    out.push_str(&format!(
        "struct ObjcFields_{n} {{\n    objc_self: *void\n\n    /// The object these fields belong to.\n    fn object(self): {n} {{\n        unsafe {{\n            return {n}.from_raw(self.objc_self)\n        }}\n    }}\n}}\n\n",
        n = name
    ));

    // Registering the class, under a name no other module's class or Apple's has.
    let runtime_name = match cs.mods[m].name.as_str() {
        "" => format!("Uni_{}", name),
        path => format!("Uni_{}_{}", path.replace('.', "_"), name),
    };
    let super_text = o.supers.first().map(|t| cs.slice(t.span()).to_string()).unwrap_or_default();
    out.push_str(&format!(
        "fn __{n}_register(): *void {{\n    unsafe {{\n        const existing = __objc<*void>(c\"rt:objc_lookUpClass\", c\"{rn}\")\n        if existing != null {{\n            return existing\n        }}\n        const cls = __objc<*void>(c\"rt:objc_allocateClassPair\", {sup}.objc_class(), c\"{rn}\", 0 as u64)\n        _ = __objc<bool>(c\"rt:class_addIvar\", cls, c\"uni_fields\", 8 as u64, 3 as u8, c\"^v\")\n        const dealloc: extern fn(*void, *void) = __{n}_dealloc\n        _ = __objc<bool>(c\"rt:class_addMethod\", cls, __objc<*void>(c\"sel:dealloc\"), dealloc, c\"v@:\")\n",
        n = name,
        rn = runtime_name,
        sup = super_text
    ));
    for (k, (imp_name, sel, types)) in registered.iter().enumerate() {
        out.push_str(&format!(
            "        const m{k}: {} = __{n}_imp_{imp_name}\n        _ = __objc<bool>(c\"rt:class_addMethod\", cls, __objc<*void>(c\"sel:{sel}\"), m{k}, c\"{enc}\")\n",
            imp_types(cs, at, s.methods.iter().find(|f| &f.name.name == imp_name).unwrap()),
            n = name,
            enc = types.replace("{", "\\{").replace("}", "\\}")
        ));
    }
    for (k, p) in o.supers.iter().skip(1).enumerate() {
        let pname = match p {
            ast::TypeExpr::Named { name, .. } => name.name.clone(),
            ast::TypeExpr::Qualified(_, name, _, _) => name.name.clone(),
            _ => {
                err("E0101", "a protocol is named by its name".into(), p.span(), "as in `NSTextInputClient`");
                continue;
            }
        };
        out.push_str(&format!(
            "        const p{k} = __objc<*void>(c\"rt:objc_getProtocol\", c\"{pname}\")\n        if p{k} != null {{\n            _ = __objc<bool>(c\"rt:class_addProtocol\", cls, p{k})\n        }}\n"
        ));
    }
    out.push_str("        __objc<void>(c\"rt:objc_registerClassPair\", cls)\n        return cls\n    }\n}\n\n");

    // `dealloc`: the fields are dropped, then the superclass's runs.
    out.push_str(&format!(
        "fn __{n}_dealloc(obj: *void, cmd: *void) {{\n    unsafe {{\n        const cls = {n}.objc_class()\n        const fields = __objc<*void>(c\"fields:{n}\", obj, cls) as *ObjcFields_{n}\n        if fields != null {{\n            __objc<void>(c\"set_fields:{n}\", obj, cls, null)\n            __{n}_end(fields.*)\n            free(fields)\n        }}\n        __objc<void>(c\"super:{n}/dealloc\", obj, cls)\n    }}\n}}\n\nfn __{n}_end(own fields: ObjcFields_{n}) {{}}\n\n",
        n = name
    ));

    // The implementations Objective-C calls.
    for (imp_name, _, _) in &registered {
        let f = s.methods.iter().find(|f| &f.name.name == imp_name).unwrap();
        write_imp(cs, at, f, out);
    }
    Some(user)
}

/// The text of a type.
fn ty_text(cs: &Classes, t: &Option<ast::TypeExpr>) -> String {
    match t {
        Some(t) => cs.slice(t.span()).to_string(),
        None => "void".into(),
    }
}

/// A method of an `extern objc class`: a body that sends its selector.
fn write_send(cs: &Classes, at: At, from: At, f: &ast::FnDecl, out: &mut String, err: &mut dyn FnMut(&'static str, String, crate::source::Span, &str)) {
    let m = at.module;
    let name = &cs.decl(at).name.name;
    let from_name = &cs.decl(from).name.name;
    let sel = match selector(f) {
        Ok(s) => s,
        Err(e) => {
            err("E0115", e, f.name.span, "the selector cannot be worked out from the name");
            return;
        }
    };
    let self_param = f.params.iter().find(|p| p.is_self);
    if is_init(&sel) && self_param.is_some_and(|p| p.mode != ast::ParamMode::Own) {
        err("E0115", format!("`{}` is an `init` method, which takes its receiver", f.name.name), f.name.span, "write `own self`");
        return;
    }
    let ret_kind = match &f.ret {
        Some(t) => cs.kind(from.module, t),
        None => Kind::Plain("v".into()),
    };
    // An ancestor's `alloc`, `new` or `init` returns this class.
    let ret_text = match (&ret_kind, &f.ret) {
        (Kind::Object(r, opt), _) if from.item != at.item && r.module == from.module && r.item == from.item && owned_family(&sel) && !sel.starts_with("copy") && !sel.starts_with("mutableCopy") => {
            if *opt { format!("{}?", name) } else { name.clone() }
        }
        _ => ty_text(cs, &f.ret),
    };
    let ret_class = match &ret_kind {
        Kind::Object(r, opt) => {
            let cname = if ret_text.trim_end_matches('?') == name { name.clone() } else { cs.name_in(m, *r).unwrap_or_else(|| ret_text.trim_end_matches('?').to_string()) };
            Some((cname, *opt))
        }
        _ => None,
    };
    if matches!(ret_kind, Kind::No) {
        let t = f.ret.as_ref().unwrap();
        err("E0605", format!("an Objective-C method cannot return `{}`", cs.slice(t.span())), t.span(), "it returns numbers, `bool`, pointers, C structs and objects");
        return;
    }
    let mut params = vec![];
    let mut pre = String::new();
    let mut args = vec![];
    for (k, p) in f.params.iter().enumerate() {
        if p.is_self {
            params.push(if p.mode == ast::ParamMode::Own { "own self".to_string() } else { "self".to_string() });
            continue;
        }
        let Some(t) = &p.ty else { continue };
        let tt = cs.slice(t.span());
        params.push(format!("{}: {}", p.name.name, tt));
        if p.mode != ast::ParamMode::Read {
            err("E0605", "the parameters of an Objective-C method are borrowed".into(), p.span, "remove `mut` or `own`");
        }
        match cs.kind(from.module, t) {
            Kind::Object(_, false) => args.push(format!("{}.raw()", p.name.name)),
            Kind::Object(_, true) => {
                pre.push_str(&format!("            var a{k}: *void = null\n            if const o = {} {{\n                a{k} = o.raw()\n            }}\n", p.name.name));
                args.push(format!("a{k}"));
            }
            Kind::Plain(_) => args.push(p.name.name.clone()),
            Kind::No => {
                err("E0605", format!("an Objective-C method cannot take `{}`", tt), t.span(), "it takes numbers, `bool`, pointers, C structs and objects");
                return;
            }
        }
    }
    let receiver = match self_param {
        Some(p) if p.mode == ast::ParamMode::Own => "__objc<*void>(c\"rt:objc_retain\", self.objc_id)".to_string(),
        Some(_) => "self.objc_id".to_string(),
        None => format!("{}.objc_class()", name),
    };
    let ctype = match &ret_kind {
        Kind::Object(..) => "*void".to_string(),
        Kind::Plain(e) if e == "v" => "void".to_string(),
        _ => ret_text.clone(),
    };
    let mut call_args = vec![receiver];
    call_args.extend(args);
    let call = format!("__objc<{}>(c\"send:{}\", {})", ctype, sel, call_args.join(", "));
    let doc = format!("    /// Sends `{}`.\n", sel);
    out.push_str(&doc);
    let ret_sig = if f.ret.is_some() { format!(": {}", ret_text) } else { String::new() };
    out.push_str(&format!("    pub unsafe fn {}({}){} {{\n        unsafe {{\n", f.name.name, params.join(", "), ret_sig));
    out.push_str(&pre);
    match ret_class {
        Some((cname, opt)) => {
            out.push_str(&format!("            const r = {}\n", call));
            let make = if owned_family(&sel) { "from_owned" } else { "from_raw" };
            if opt {
                out.push_str(&format!("            if r == null {{\n                return None\n            }}\n            return {}.{}(r)\n", cname, make));
            } else {
                out.push_str(&format!(
                    "            if r == null {{\n                panic(\"`{}` of the Objective-C class {} returned nil\")\n            }}\n            return {}.{}(r)\n",
                    sel, from_name, cname, make
                ));
            }
        }
        None if f.ret.is_some() => out.push_str(&format!("            return {}\n", call)),
        None => out.push_str(&format!("            {}\n", call)),
    }
    out.push_str("        }\n    }\n\n");
}

/// A method of a defined class, on the class's struct: it calls the fields' method.
fn write_forward(cs: &Classes, at: At, f: &ast::FnDecl, out: &mut String) {
    let name = &cs.decl(at).name.name;
    if f.ret_ref.is_some() || f.is_async || !f.generics.is_empty() {
        return;
    }
    let has_self = f.params.iter().any(|p| p.is_self);
    let mut params = vec![];
    let mut args = vec![];
    for p in &f.params {
        if p.is_self {
            params.push("self".to_string());
            continue;
        }
        let mode = match p.mode {
            ast::ParamMode::Read => "",
            ast::ParamMode::Mut => "mut ",
            ast::ParamMode::Own => "own ",
        };
        let mut text = format!("{}{}: {}", mode, p.name.name, ty_text(cs, &p.ty));
        if let Some(d) = &p.default {
            text.push_str(&format!(" = {}", cs.slice(d.span)));
        }
        params.push(text);
        args.push(format!("{}{}", if p.mode == ast::ParamMode::Mut { "mut " } else { "" }, p.name.name));
    }
    let ret = if f.ret.is_some() { format!(": {}", ty_text(cs, &f.ret)) } else { String::new() };
    let public = if f.public { "pub " } else { "" };
    let unsafe_kw = if f.is_unsafe { "unsafe " } else { "" };
    let ret_kw = if f.ret.is_some() { "return " } else { "" };
    if has_self {
        out.push_str(&format!(
            "    {public}{unsafe_kw}fn {fname}({ps}){ret} {{\n        unsafe {{\n            const fields = __objc<*void>(c\"fields:{n}\", self.objc_id, {n}.objc_class()) as *ObjcFields_{n}\n            {ret_kw}fields.{fname}({args})\n        }}\n    }}\n\n",
            fname = f.name.name,
            ps = params.join(", "),
            n = name,
            args = args.join(", ")
        ));
    } else {
        out.push_str(&format!(
            "    {public}{unsafe_kw}fn {fname}({ps}){ret} {{\n        unsafe {{\n            {ret_kw}ObjcFields_{n}.{fname}({args})\n        }}\n    }}\n\n",
            fname = f.name.name,
            ps = params.join(", "),
            n = name,
            args = args.join(", ")
        ));
    }
}

/// Whether a defined class's method is registered with the runtime: its name, selector and type
/// encoding, when it has `self` and what it takes and returns can cross. A method that cannot
/// is Uni's alone, unless it says its selector, which is then an error.
fn write_imp_plan(cs: &Classes, at: At, f: &ast::FnDecl, err: &mut dyn FnMut(&'static str, String, crate::source::Span, &str)) -> Option<(String, String, String)> {
    let m = at.module;
    let asked = f.attrs.iter().any(|a| a.name == "selector");
    let mut refuse = |why: String, span: crate::source::Span| {
        if asked {
            err("E0605", why, span, "a method with `@selector` is called by Objective-C");
        }
        None
    };
    if !f.params.iter().any(|p| p.is_self) {
        return refuse(format!("`{}` has no `self`, so Objective-C cannot call it", f.name.name), f.name.span);
    }
    if f.ret_ref.is_some() || f.is_async || !f.generics.is_empty() {
        return refuse(format!("`{}` cannot be called by Objective-C", f.name.name), f.name.span);
    }
    let mut enc = match &f.ret {
        None => "v".to_string(),
        Some(t) => match cs.kind(m, t) {
            Kind::Plain(e) => e,
            Kind::Object(..) => "@".into(),
            Kind::No => return refuse(format!("an Objective-C method cannot return `{}`", cs.slice(t.span())), t.span()),
        },
    };
    enc.push_str("@:");
    for p in f.params.iter().filter(|p| !p.is_self) {
        if p.mode != ast::ParamMode::Read || p.default.is_some() {
            return refuse("the parameters of an Objective-C method are borrowed and have no defaults".into(), p.span);
        }
        match p.ty.as_ref().map(|t| (t, cs.kind(m, t))) {
            Some((_, Kind::Plain(e))) => enc.push_str(&e),
            Some((_, Kind::Object(..))) => enc.push('@'),
            Some((t, Kind::No)) => return refuse(format!("an Objective-C method cannot take `{}`", cs.slice(t.span())), t.span()),
            None => return None,
        }
    }
    match selector(f) {
        Ok(sel) => Some((f.name.name.clone(), sel, enc)),
        Err(e) if asked => {
            err("E0115", e, f.name.span, "the selector cannot be worked out from the name");
            None
        }
        Err(_) => None,
    }
}

/// The `extern fn` type of a method's implementation.
fn imp_types(cs: &Classes, at: At, f: &ast::FnDecl) -> String {
    let m = at.module;
    let c = |t: &ast::TypeExpr| match cs.kind(m, t) {
        Kind::Object(..) => "*void".to_string(),
        _ => cs.slice(t.span()).to_string(),
    };
    let mut ps = vec!["*void".to_string(), "*void".to_string()];
    ps.extend(f.params.iter().filter(|p| !p.is_self).filter_map(|p| p.ty.as_ref().map(c)));
    let ret = match &f.ret {
        Some(t) => format!(": {}", c(t)),
        None => String::new(),
    };
    format!("extern fn({}){}", ps.join(", "), ret)
}

/// The function Objective-C calls for a defined class's method: it finds the fields and calls
/// their method, turning objects into Uni's and back.
fn write_imp(cs: &Classes, at: At, f: &ast::FnDecl, out: &mut String) {
    let m = at.module;
    let name = &cs.decl(at).name.name;
    let sel = selector(f).unwrap_or_default();
    let mut ps = vec!["obj: *void".to_string(), "cmd: *void".to_string()];
    let mut pre = String::new();
    let mut args = vec![];
    for (k, p) in f.params.iter().filter(|p| !p.is_self).enumerate() {
        let t = p.ty.as_ref().unwrap();
        match cs.kind(m, t) {
            Kind::Object(c, opt) => {
                ps.push(format!("a{}: *void", k));
                let cname = cs.name_in(m, c).unwrap_or_else(|| cs.slice(t.span()).trim_end_matches('?').to_string());
                if opt {
                    pre.push_str(&format!("        var v{k}: {cname}? = None\n        if a{k} != null {{\n            v{k} = {cname}.from_raw(a{k})\n        }}\n"));
                } else {
                    pre.push_str(&format!("        const v{k} = {cname}.from_raw(a{k})\n"));
                }
                args.push(format!("v{}", k));
            }
            _ => {
                ps.push(format!("a{}: {}", k, cs.slice(t.span())));
                args.push(format!("a{}", k));
            }
        }
    }
    let ret_kind = f.ret.as_ref().map(|t| cs.kind(m, t));
    let ret = match (&ret_kind, &f.ret) {
        (Some(Kind::Object(..)), _) => ": *void".to_string(),
        (_, Some(t)) => format!(": {}", cs.slice(t.span())),
        _ => String::new(),
    };
    out.push_str(&format!("fn __{n}_imp_{}({}){} {{\n    unsafe {{\n        const fields = __objc<*void>(c\"fields:{n}\", obj, {n}.objc_class()) as *ObjcFields_{n}\n", f.name.name, ps.join(", "), ret, n = name));
    out.push_str(&pre);
    let call = format!("fields.{}({})", f.name.name, args.join(", "));
    match ret_kind {
        Some(Kind::Object(_, opt)) => {
            out.push_str(&format!("        const r = {}\n", call));
            let give = if owned_family(&sel) {
                "__objc<*void>(c\"rt:objc_retain\", o.raw())".to_string()
            } else {
                "__objc<*void>(c\"rt:objc_autorelease\", __objc<*void>(c\"rt:objc_retain\", o.raw()))".to_string()
            };
            if opt {
                out.push_str(&format!("        if const o = r {{\n            return {}\n        }}\n        return null\n", give));
            } else {
                out.push_str(&format!("        const o = r\n        return {}\n", give));
            }
        }
        Some(_) => out.push_str(&format!("        return {}\n", call)),
        None => out.push_str(&format!("        {}\n", call)),
    }
    out.push_str("    }\n}\n\n");
}
