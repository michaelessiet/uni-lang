//! Component types (docs/proposals/ui.md section 5.1, F5 and F6; decision 0017): structs that
//! implement the standard library's `ui.Component`, which the compiler knows as it knows
//! `Display`.
//!
//! - A component's `view` must be `fn view(self): ui.View<C>` with `C` the struct itself
//!   (E0137).
//! - `@state` marks a field as the component's own state; on any other struct it is E0006.
//! - Where a `ui.View<P>` is expected, a component type is called like a function, through a
//!   constructor derived from its fields (`component_call`). Anywhere else that is E0408.
//! - A component placed by a parent cannot change its props, the fields not marked `@state`,
//!   through a `mut` parameter (E0409).
//! - A field of type `ui.Event<T>` with no default needs none: it is an event no one hears.
//! - `on_toggle: self.on_toggle`, an event of the component given where one of its handlers is
//!   expected, forwards it: the handler calls the event of the component it is given.
//!
//! The methods the framework calls (`ui_instance`, `ui_props`, `ui_listen`) are written by
//! `components.rs` at the crate's root, before checking.

use std::collections::HashMap;

use super::*;

/// What a component's field becomes in its derived constructor.
#[derive(Clone)]
enum FieldKind {
    /// `String`: given as a `str`, and copied.
    Text,
    /// `List<T>` of copyable `T`: given as a `[T]`, and copied.
    Items(Ty),
    /// `ui.Event<T>`: given as the parent's `fn(mut P, own T)`; `None` for `Event<void>`.
    Event(Option<Ty>),
    /// `children: ui.Children`: given by the block after the call.
    Children,
    /// Anything else: given as it is.
    Plain,
}

impl<'a> Checker<'a> {
    /// The standard library's `ui` module, once a program loads it.
    fn ui_module(&self) -> Option<usize> {
        self.ui_component.map(|(_, m)| m)
    }

    /// An item of `ui`, which the compiler's lowering of component calls uses.
    fn ui_item(&self, name: &str) -> Option<Sym> {
        let m = self.ui_module()?;
        self.own_items[m].get(name).map(|(s, _, _)| *s)
    }

    fn ui_fn(&self, name: &str) -> Option<usize> {
        match self.ui_item(name)? {
            Sym::Fn(f) => Some(f),
            _ => None,
        }
    }

    fn ui_struct(&self, name: &str) -> Option<usize> {
        match self.ui_item(name)? {
            Sym::Struct(s) => Some(s),
            _ => None,
        }
    }

    /// Finds `ui.Component` among the interfaces, once they are declared.
    pub(super) fn find_ui_component(&mut self) {
        for (i, iface) in self.ifaces.iter().enumerate() {
            let m = self.module_at(iface.span);
            if iface.name == "Component" && self.module_names.get(m).map(|n| n == "ui").unwrap_or(false) && self.module_prefixes[m].starts_with(crate::modules::STD_PREFIX) {
                self.ui_component = Some((i, m));
            }
        }
    }

    /// Whether struct `sid` (or the template it is an instance of) implements `ui.Component`.
    pub(super) fn is_component(&self, sid: usize) -> bool {
        let Some((i, _)) = self.ui_component else { return false };
        let tid = self.structs[sid].template.as_ref().map(|t| t.0).unwrap_or(sid);
        self.structs[tid].implements.contains(&i)
    }

    /// `P` when `t` is `ui.View<P>`.
    pub(super) fn view_target(&self, t: &Ty) -> Option<Ty> {
        let Ty::Struct(vid) = t else { return None };
        let view = self.ui_struct("View")?;
        match &self.structs[*vid].template {
            Some((tid, args)) if *tid == view && args.len() == 1 => Some(args[0].clone()),
            _ => None,
        }
    }

    /// Whether field `fi` of struct `sid` is declared `ui.Event<T>`.
    fn declared_event(&self, sid: usize, fi: usize) -> bool {
        let name = &self.structs[sid].fields[fi].name;
        let Some(f) = self.structs[sid].decl.fields.iter().find(|f| &f.name.name == name) else { return false };
        let Some(ui) = self.ui_module() else { return false };
        let home = self.module_at(self.structs[sid].span);
        match &f.ty {
            ast::TypeExpr::Qualified(m, n, args, _) => n.name == "Event" && args.len() == 1 && self.module_links_to(home, &m.name) == Some(ui),
            ast::TypeExpr::Named { name, args, .. } => name.name == "Event" && args.len() == 1 && home == ui,
            _ => false,
        }
    }

    /// The module a file imports under `name`, looked up without entering the module.
    fn module_links_to(&self, m: usize, name: &str) -> Option<usize> {
        let scope = if m == self.cur_module { &self.imports } else { &self.saved_scopes[m].imports };
        scope.get(name).copied()
    }

    /// What field `fi` of component `sid` is in the derived constructor.
    fn field_kind(&self, sid: usize, fi: usize) -> FieldKind {
        let f = &self.structs[sid].fields[fi];
        let children = self.ui_struct("Children");
        match &f.ty {
            Ty::String => FieldKind::Text,
            Ty::List(e) if !self.uncopyable(e) => FieldKind::Items((**e).clone()),
            Ty::Struct(s) if Some(*s) == children && f.name == "children" => FieldKind::Children,
            Ty::Fn(ps, r, _) if **r == Ty::Void && ps.len() <= 1 && self.declared_event(sid, fi) => FieldKind::Event(ps.first().cloned()),
            _ => FieldKind::Plain,
        }
    }

    /// Whether field `fi` of struct `sid` is marked `@state`.
    pub(super) fn is_state_field(&self, sid: usize, fi: usize) -> bool {
        let tid = self.structs[sid].template.as_ref().map(|t| t.0).unwrap_or(sid);
        let name = &self.structs[sid].fields[fi].name;
        self.structs[tid].decl.fields.iter().any(|f| &f.name.name == name && f.attrs.iter().any(|a| a.name == "state"))
    }

    /// F5 and F6 for every struct: `view` has the right type, and `@state` is only on
    /// components. Run once interfaces are listed.
    pub(super) fn check_components(&mut self) {
        let view = self.ui_struct("View");
        for sid in 0..self.structs.len() {
            if self.structs[sid].template.as_ref().map(|(t, _)| *t != sid).unwrap_or(false) {
                continue;
            }
            let decl = self.structs[sid].decl;
            let component = self.is_component(sid);
            for f in &decl.fields {
                for a in &f.attrs {
                    if a.name != "state" {
                        continue;
                    }
                    if a.arg.is_some() {
                        self.err(Diagnostic::new("E0006", "`@state` takes no argument", a.span, "write `@state`"));
                    } else if !component {
                        self.err(
                            Diagnostic::new("E0006", format!("`@state` on a field of `{}`, which is not a component", decl.name.name), a.span, "only a component's fields can be its state")
                                .related(decl.name.span, "a component is a struct that `implements ui.Component`"),
                        );
                    }
                }
            }
            if !component {
                continue;
            }
            let name = decl.name.name.clone();
            let span = self.structs[sid].span;
            if !self.structs[sid].tparams.is_empty() {
                self.err(unsupported("generic component types", span));
                continue;
            }
            let Some(view) = view else { continue };
            let want = Ty::Struct(self.instance(view, vec![Ty::Struct(sid)], span));
            let want_text = format!("fn view(self): ui.View<{}>", name);
            match self.structs[sid].methods.get("view").copied() {
                None => {
                    let iface = self.ui_component.map(|(i, _)| self.ifaces[i].span).unwrap_or(span);
                    let at = decl.implements.iter().map(|t| t.span()).next().unwrap_or(span);
                    let d = Diagnostic::new("E0137", format!("`{}` implements `ui.Component` but has no `view`", name), at, format!("add `{}`, which says what it shows", want_text))
                        .related(span, "declared here")
                        .related(iface, "`Component` is declared here");
                    self.err(d);
                }
                Some(f) => {
                    let info = &self.fns[f];
                    let ok = info.params.len() == 1 && info.params[0].is_self && info.params[0].mode == ParamMode::Read && info.ret == want && !info.is_async && !info.ret_ref;
                    if !ok {
                        let fspan = info.span;
                        let got = self.show(&info.ret);
                        let label = if info.ret != want { format!("it returns `{}`", got) } else { "it must take `self` read-only and nothing else".to_string() };
                        self.err(Diagnostic::new("E0137", format!("`{}` implements `ui.Component`, so its `view` must be `{}`", name, want_text), fspan, label));
                    }
                }
            }
        }
    }

    /// `SearchBox(placeholder: "x", on_search: ...)`: a component placed in the view expected
    /// here (F5). The call becomes, in the checked program:
    ///
    /// ```text
    /// { const link = ui.ui_link<P>()
    ///   View<P>.ui_component(SearchBox { ... }.ui_instance(), key, link, children) }
    /// ```
    ///
    /// where each `String` or `List<T>` prop is a copy of the `str` or `[T]` given, each event
    /// is the parent's handler wrapped by `ui.ui_event`, which queues it on the link's outbox,
    /// and `children` is the block after the call, lowered by the parent.
    pub(super) fn component_call(&mut self, sid: usize, callee: Span, args: &[ast::Arg], span: Span, exp: Option<&Ty>) -> ir::Expr {
        let cname = self.structs[sid].name.clone();
        let Some(p) = exp.and_then(|t| self.view_target(t)) else {
            let shown = exp.map(|t| self.show(t));
            let label = match shown {
                Some(t) => format!("a `{}` is expected here, not a view", t),
                None => "nothing here expects a view".to_string(),
            };
            let mut d = Diagnostic::new("E0408", format!("`{}` is a component, so calling it places it in a view, which is not expected here", cname), callee, label);
            // For the value itself: the struct literal, when every argument is named.
            if args.iter().all(|a| a.name.as_ref().is_some_and(|n| n.name != "key") && kids_block(a).is_none()) {
                let fields: Vec<String> = args.iter().map(|a| format!("{}: {}", a.name.as_ref().unwrap().name, self.text(a.value.span))).collect();
                let lit = if fields.is_empty() { format!("{} {{}}", self.text(callee)) } else { format!("{} {{ {} }}", self.text(callee), fields.join(", ")) };
                d = d.suggestion(format!("for the value itself, write a struct literal: `{}`", lit), vec![edit(span, lit.clone())]);
            }
            self.err(d);
            return ir::Expr::poison(span);
        };
        self.placed.insert(sid);
        self.placed_by.push((self.cur_fid, sid));
        let (Some(link_fn), Some(event_fn), Some(event_void_fn), Some(children_fn), Some(view_sid)) =
            (self.ui_fn("ui_link"), self.ui_fn("ui_event"), self.ui_fn("ui_event_void"), self.ui_fn("ui_children"), self.ui_struct("View"))
        else {
            return ir::Expr::poison(span);
        };
        let Some(&instance_fn) = self.structs[sid].methods.get("ui_instance") else { return ir::Expr::poison(span) };
        let view_ty = Ty::Struct(self.instance(view_sid, vec![p.clone()], span));
        let Ty::Struct(vid) = view_ty.clone() else { unreachable!() };
        let Some(&place_fn) = self.structs[vid].methods.get("ui_component") else { return ir::Expr::poison(span) };
        // Arguments to fields: by position in the order of the fields, by name, and the block.
        let nfields = self.structs[sid].fields.len();
        let kinds: Vec<FieldKind> = (0..nfields).map(|fi| self.field_kind(sid, fi)).collect();
        let children_at = kinds.iter().position(|k| matches!(k, FieldKind::Children));
        let mut slots: Vec<Option<&ast::Arg>> = vec![None; nfields];
        let mut key: Option<&ast::Arg> = None;
        let mut written = vec![];
        let mut unknown = false;
        let mut pos = 0;
        let kids = args.last().filter(|a| kids_block(a).is_some());
        let plain = if kids.is_some() { &args[..args.len() - 1] } else { args };
        for a in plain {
            match &a.name {
                None => {
                    if pos >= nfields {
                        self.arity_error(&format!("`{}`", cname), nfields, plain.len(), span);
                        return ir::Expr::poison(span);
                    }
                    slots[pos] = Some(a);
                    written.push(pos);
                    pos += 1;
                }
                Some(n) if n.name == "key" => {
                    if key.is_some() {
                        self.err(Diagnostic::new("E0102", "`key` is given twice", n.span, "given again here"));
                    }
                    key = Some(a);
                }
                Some(n) => match self.structs[sid].fields.iter().position(|f| f.name == n.name) {
                    Some(fi) if slots[fi].is_none() => {
                        self.add_ref(Sym::Field(sid, fi), n.span);
                        self.check_field_visible(sid, fi, n.span);
                        slots[fi] = Some(a);
                        written.push(fi);
                    }
                    Some(_) => self.err(Diagnostic::new("E0102", format!("`{}` is given twice", n.name), n.span, "given again here")),
                    None => {
                        let mut cands: Vec<(String, Option<Span>)> = self.structs[sid].fields.iter().map(|f| (f.name.clone(), Some(f.span))).collect();
                        cands.push(("key".into(), None));
                        let mut d = Diagnostic::new("E0103", format!("`{}` has no field named `{}`", cname, n.name), n.span, "unknown field; a component takes its fields and `key`");
                        if let Some((best, at)) = closest(&n.name, &cands) {
                            if let Some(at) = at {
                                d = d.related(at, "a similar field is declared here");
                            }
                            let line = self.line_of(n.span);
                            d = d.suggestion(format!("change `{}` to `{}` on line {}", n.name, best, line), vec![edit(n.span, best.clone())]);
                        }
                        self.err(d);
                        self.expr(&a.value, None);
                        unknown = true;
                    }
                },
            }
        }
        if let Some(k) = kids {
            match children_at {
                Some(fi) if slots[fi].is_some() => {
                    self.err(Diagnostic::new("E0102", "`children` is given twice", k.value.span, "the block after the call gives `children`, which is given before it too"));
                }
                Some(fi) => {
                    slots[fi] = Some(k);
                    written.push(fi);
                }
                None => {
                    let d = Diagnostic::new("E0101", format!("`{}` takes no block after the call", cname), k.value.span, "a component takes children only with a field `children: ui.Children`")
                        .related(self.structs[sid].span, "declared here");
                    self.err(d);
                    return ir::Expr::poison(span);
                }
            }
        }
        // The link the events and children go through.
        let mut psub = HashMap::new();
        psub.insert(self.fns[link_fn].tparams[0], p.clone());
        let link_init = self.direct_call(link_fn, vec![], psub.clone(), span);
        let link_ty = link_init.ty.clone();
        let link = self.hidden_local("link", link_ty.clone(), LocalKind::Owning, false, span);
        let link_ref = |c: &mut Self| ir::Arg { expr: c.mk(K::Local(link), link_ty.clone(), span), mode: ParamMode::Read };
        let mut values = vec![];
        let mut views: Option<ir::Expr> = None;
        let mut missing = vec![];
        for fi in 0..nfields {
            let fname = self.structs[sid].fields[fi].name.clone();
            let fspan = self.structs[sid].fields[fi].span;
            let fty = self.structs[sid].fields[fi].ty.clone();
            let kind = kinds[fi].clone();
            let Some(a) = slots[fi] else {
                // Not given: the default, an event no one hears, or no children.
                let v = match (&kind, self.structs[sid].fields[fi].default) {
                    (_, Some(def)) => {
                        let saved = std::mem::replace(&mut self.cur, Ctx::global());
                        let home = self.module_at(def.span);
                        let prev = self.enter(home);
                        let mut v = self.expr_as(def, &fty);
                        self.enter(prev);
                        self.cur = saved;
                        v.span = span;
                        v
                    }
                    (FieldKind::Event(t), None) => self.unheard_event(t.clone(), span),
                    (FieldKind::Children, None) => {
                        let mut sub = psub.clone();
                        sub.insert(self.fns[children_fn].tparams[0], p.clone());
                        let arg = link_ref(self);
                        self.direct_call(children_fn, vec![arg], sub, span)
                    }
                    _ => {
                        missing.push((fname, fspan));
                        ir::Expr::poison(span)
                    }
                };
                values.push(v);
                continue;
            };
            let v = match &kind {
                FieldKind::Text | FieldKind::Items(_) => {
                    let pty = match &kind {
                        FieldKind::Items(e) => Ty::Slice(Box::new(e.clone())),
                        _ => Ty::Str,
                    };
                    let arg = self.check_arg(&cname, &fname, ParamMode::Read, &pty, fspan, a, None);
                    if arg.expr.ty.is_poison() {
                        arg.expr
                    } else {
                        let s = arg.expr.span;
                        self.mk(K::Builtin(Builtin::Copy, vec![arg]), fty.clone(), s)
                    }
                }
                FieldKind::Event(t) => {
                    let (pty, f) = match t {
                        Some(t) => (fn_ty(vec![p.clone(), t.clone()], Ty::Void, Modes::of([ParamMode::Mut, ParamMode::Own])), event_fn),
                        None => (fn_ty(vec![p.clone()], Ty::Void, Modes::of([ParamMode::Mut])), event_void_fn),
                    };
                    let h = self.check_arg(&cname, &fname, ParamMode::Own, &pty, fspan, a, None);
                    if h.expr.ty.is_poison() {
                        h.expr
                    } else {
                        let mut sub = HashMap::new();
                        let tps = self.fns[f].tparams.clone();
                        sub.insert(tps[0], p.clone());
                        if let (Some(t), Some(&tp)) = (t, tps.get(1)) {
                            sub.insert(tp, t.clone());
                        }
                        let l = link_ref(self);
                        let s = h.expr.span;
                        self.direct_call(f, vec![l, h], sub, s)
                    }
                }
                FieldKind::Children => {
                    let lt = Ty::List(Box::new(view_ty.clone()));
                    let arg = self.check_arg(&cname, &fname, ParamMode::Own, &lt, fspan, a, None);
                    views = Some(arg.expr);
                    let mut sub = HashMap::new();
                    sub.insert(self.fns[children_fn].tparams[0], p.clone());
                    let l = link_ref(self);
                    self.direct_call(children_fn, vec![l], sub, span)
                }
                FieldKind::Plain => self.check_arg(&cname, &fname, ParamMode::Own, &fty, fspan, a, None).expr,
            };
            values.push(v);
        }
        if unknown {
            return ir::Expr::poison(span);
        }
        if !missing.is_empty() {
            let list: Vec<String> = missing.iter().map(|(n, _)| format!("`{}`", n)).collect();
            let mut d = Diagnostic::new(
                "E0102",
                format!("missing {} {} for `{}`", if list.len() == 1 { "argument" } else { "arguments" }, join_and(&list), cname),
                span,
                "each field without a default is given by the parent",
            );
            for (n, at) in &missing {
                d = d.related(*at, format!("`{}` declared here", n));
            }
            self.err(d);
            return ir::Expr::poison(span);
        }
        if values.iter().any(|v| v.ty.is_poison()) {
            return ir::Expr::poison(span);
        }
        let key = match key {
            Some(a) => {
                let kt = Ty::Option(Box::new(I64));
                self.check_arg(&cname, "key", ParamMode::Read, &kt, callee, a, None)
            }
            None => ir::Arg { expr: self.mk(K::NoneLit, Ty::Option(Box::new(I64)), span), mode: ParamMode::Read },
        };
        let order = ir::order_of(&written, values.len());
        let value = self.mk(K::StructLit(sid, values, order), Ty::Struct(sid), span);
        let mounted = self.direct_call(instance_fn, vec![ir::Arg { expr: value, mode: ParamMode::Own }], HashMap::new(), span);
        let views = match views {
            Some(v) => v,
            None => {
                let lt = Ty::List(Box::new(view_ty.clone()));
                self.mk(K::Builtin(Builtin::ListNew, vec![]), lt, span)
            }
        };
        let link_val = self.mk(K::Local(link), link_ty.clone(), span);
        let link_val = self.mk(K::Move(Box::new(link_val)), link_ty.clone(), span);
        let call_args = vec![
            ir::Arg { expr: mounted, mode: ParamMode::Own },
            key,
            ir::Arg { expr: link_val, mode: ParamMode::Own },
            ir::Arg { expr: views, mode: ParamMode::Own },
        ];
        let sub = self.struct_subst(vid);
        let call = self.direct_call(place_fn, call_args, sub, span);
        let stmts = vec![ir::Stmt::Let { local: link, init: link_init }];
        self.mk(K::Block(Box::new(ir::Block { stmts }), Some(Box::new(call))), view_ty, span)
    }

    /// An event no one hears, for a `ui.Event<T>` field with no default and no handler.
    pub(super) fn unheard_event(&mut self, t: Option<Ty>, span: Span) -> ir::Expr {
        match t {
            Some(t) => {
                let Some(f) = self.ui_fn("ui_unheard") else { return ir::Expr::poison(span) };
                let mut sub = HashMap::new();
                sub.insert(self.fns[f].tparams[0], t);
                self.direct_call(f, vec![], sub, span)
            }
            None => {
                let Some(f) = self.ui_fn("ui_unheard_void") else { return ir::Expr::poison(span) };
                self.direct_call(f, vec![], HashMap::new(), span)
            }
        }
    }

    /// The default of a component's `ui.Event<T>` field that has none, in a struct literal.
    pub(super) fn event_default(&mut self, sid: usize, fi: usize, span: Span) -> Option<ir::Expr> {
        if !self.is_component(sid) {
            return None;
        }
        match self.field_kind(sid, fi) {
            FieldKind::Event(t) => Some(self.unheard_event(t, span)),
            _ => None,
        }
    }

    /// Notes a change to `target`, a place being changed: one of a component's props reached
    /// through a `mut` parameter, which E0409 refuses if a parent places the component.
    pub(super) fn note_prop_write(&mut self, target: &ir::Expr, span: Span) {
        // The framework's own methods move props in.
        if self.ui_component.is_none() || self.generated_files.contains(&self.src.file_index(span.lo)) {
            return;
        }
        let mut e = target;
        loop {
            match &e.kind {
                K::Field(b, fi) => {
                    if let (K::Local(root), Ty::Struct(sid)) = (&b.kind, &b.ty) {
                        let l = &self.cur.locals[*root];
                        if l.kind == LocalKind::Param(ParamMode::Mut) && self.is_component(*sid) && !self.is_state_field(*sid, *fi) {
                            self.prop_writes.push((span, *sid, *fi));
                            self.prop_writes_by.push((self.cur_fid, span, *sid, *fi));
                        }
                        return;
                    }
                    e = b;
                }
                K::TupleField(b, _) | K::Index(b, _) | K::Coerce(Coerce::BoxDeref, b) => e = b,
                _ => return,
            }
        }
    }

    /// E0409 for each change to a prop of a component that a parent places.
    pub(super) fn report_prop_writes(&mut self) {
        let writes = std::mem::take(&mut self.prop_writes);
        let mut seen = std::collections::HashSet::new();
        for (span, sid, fi) in writes {
            if !self.placed.contains(&sid) || !seen.insert(span) {
                continue;
            }
            let (fname, fspan) = (self.structs[sid].fields[fi].name.clone(), self.structs[sid].fields[fi].span);
            let cname = self.structs[sid].name.clone();
            let d = Diagnostic::new("E0409", format!("`{}` is set by the parent", fname), span, format!("`{}` is a prop of `{}`, given again each time the parent's view is built, so a change here would be lost", fname, cname))
                .related(fspan, format!("to keep it in the component, mark it `@state`; to change the parent's value, send an event"));
            self.err(d);
        }
    }

    /// `on_toggle: self.on_toggle` where a handler of the component is expected: the event is
    /// forwarded, by a handler that calls it on the component it is given,
    /// `(me) => me.on_toggle()`, since `self` in a view is the component as it was built.
    pub(super) fn forwarded_event(&mut self, base: &ast::Expr, name: &ast::Ident, span: Span, exp: Option<&Ty>) -> Option<ir::Expr> {
        let ast::ExprKind::Name(b) = &base.kind else { return None };
        if b.name != "self" {
            return None;
        }
        let exp_fn = match exp? {
            Ty::Option(t) => (**t).clone(),
            t => t.clone(),
        };
        let Ty::Fn(eps, er, em) = &exp_fn else { return None };
        if **er != Ty::Void || eps.is_empty() || em.get(0) != ParamMode::Mut {
            return None;
        }
        let local = self.lookup_local("self")?;
        let Ty::Struct(sid) = self.cur.locals[local].ty.clone() else { return None };
        if eps[0] != Ty::Struct(sid) || !self.is_component(sid) {
            return None;
        }
        let fi = self.structs[sid].fields.iter().position(|f| f.name == name.name)?;
        let FieldKind::Event(t) = self.field_kind(sid, fi) else { return None };
        let rest: Vec<Ty> = t.into_iter().collect();
        if rest.as_slice() != &eps[1..] {
            return None;
        }
        let me = ast::Ident { name: "__forwarded".into(), span };
        let value = ast::Ident { name: "__value".into(), span };
        let mut params = vec![ast::ClosureParam { mode: ParamMode::Read, mode_span: None, name: me.clone(), ty: None }];
        let mut call_args = vec![];
        if !rest.is_empty() {
            params.push(ast::ClosureParam { mode: ParamMode::Read, mode_span: None, name: value.clone(), ty: None });
            call_args.push(ast::Arg { name: None, mut_span: None, value: ast::Expr { kind: ast::ExprKind::Name(value), span } });
        }
        let callee = ast::Expr { kind: ast::ExprKind::Field(Box::new(ast::Expr { kind: ast::ExprKind::Name(me), span }), name.clone()), span };
        let body = ast::ClosureBody::Expr(ast::Expr { kind: ast::ExprKind::Call { callee: Box::new(callee), args: call_args }, span });
        self.add_ref(Sym::Field(sid, fi), name.span);
        Some(self.closure(&params, &body, false, span, Some(&exp_fn)))
    }
}
