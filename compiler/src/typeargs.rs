//! Type arguments checked against what generic code does with values of its type parameters
//! (SPEC.md section 11). A task, an owned closure or a `shared` value keeps a value after the
//! call that made it, so a type parameter whose values are kept that way cannot stand for a
//! view (E0315). Code that copies values of a type parameter cannot be given a type that
//! cannot be copied: a closure, a task, or a type holding one (E0316).
//!
//! What each generic function needs of its type parameters is worked out from its body and
//! follows calls from one generic function to another, so the error points at the call that
//! gives the type argument, and at the place in the generic code that needs it.

use std::collections::{HashMap, HashSet};

use crate::diag::Diagnostic;
use crate::ir::{self, Builtin, Coerce, ExprKind as K, FnId, Program};
use crate::source::Span;
use crate::types::{show, Ty, TypeNames};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Need {
    /// Values are kept past the call: the type cannot be a view.
    Own,
    /// Values are copied: the type must be one that can be.
    Copy,
}

const NEEDS: [Need; 2] = [Need::Own, Need::Copy];

/// The place in generic code that makes the need.
#[derive(Clone, Debug)]
struct Why {
    span: Span,
    text: String,
}

/// The names types are shown with, as the checker shows them.
pub struct Names {
    pub structs: Vec<String>,
    pub enums: Vec<String>,
    pub params: Vec<String>,
    pub ifaces: Vec<String>,
}

impl TypeNames for Names {
    fn struct_name(&self, id: usize) -> &str {
        &self.structs[id]
    }
    fn enum_name(&self, id: usize) -> &str {
        &self.enums[id]
    }
    fn param_name(&self, id: u32) -> &str {
        &self.params[id as usize]
    }
    fn iface_name(&self, id: usize) -> &str {
        &self.ifaces[id]
    }
}

/// A use of a generic function with type arguments: a call, a function value or a closure.
struct Site {
    caller: FnId,
    callee: FnId,
    targs: Vec<Ty>,
    span: Span,
}

/// What each generic function needs of its type parameters, kept by `uni dev` to check the
/// calls in a changed body without working it out again (`check/hot.rs`).
pub struct Needs(HashMap<(FnId, u32, Need), Why>);

/// The calls of generic functions in `fids` (none of them generic), checked against what was
/// worked out for the whole program.
pub fn check_sites(p: &Program, needs: &Needs, fids: &[FnId], names: &Names) -> Vec<Diagnostic> {
    let mut sites = vec![];
    for &fid in fids {
        collect_sites(p, fid, &mut sites);
    }
    report(p, &needs.0, &sites, names)
}

fn collect_sites(p: &Program, fid: FnId, sites: &mut Vec<Site>) {
    ir::walk_block(&p.fns[fid].body, &mut |e| {
        let (callee, targs) = match &e.kind {
            K::Call(g, targs, _, _) | K::FnRef(g, targs) => (*g, targs),
            K::Closure(lit) => (lit.fid, &lit.targs),
            _ => return,
        };
        if !targs.is_empty() && targs.len() == p.fns[callee].tparams.len() {
            sites.push(Site { caller: fid, callee, targs: targs.clone(), span: e.span });
        }
    });
}

/// The calls of generic functions checked, with what was worked out of the generic functions.
/// `copied[f][i]`: parameter `i` of async function `f` is a copy its task keeps.
pub fn check_keep(p: &Program, copied: &[Vec<bool>], names: &Names) -> (Vec<Diagnostic>, Needs) {
    let mut needs: HashMap<(FnId, u32, Need), Why> = HashMap::new();
    let mut sites = vec![];
    for (fid, f) in p.fns.iter().enumerate() {
        if !f.tparams.is_empty() {
            direct_needs(p, fid, copied.get(fid).map(|c| c.as_slice()).unwrap_or(&[]), &mut needs);
        }
        ir::walk_block(&f.body, &mut |e| {
            let (callee, targs) = match &e.kind {
                K::Call(g, targs, _, _) | K::FnRef(g, targs) => (*g, targs),
                K::Closure(lit) => (lit.fid, &lit.targs),
                _ => return,
            };
            if !targs.is_empty() && targs.len() == p.fns[callee].tparams.len() {
                sites.push(Site { caller: fid, callee, targs: targs.clone(), span: e.span });
            }
        });
    }
    // A generic caller needs of its own type parameters what it passes on.
    loop {
        let mut added = false;
        for s in &sites {
            let caller = &p.fns[s.caller];
            if caller.tparams.is_empty() {
                continue;
            }
            for (i, &tp) in p.fns[s.callee].tparams.iter().enumerate() {
                for need in NEEDS {
                    let Some(why) = needs.get(&(s.callee, tp, need)).cloned() else { continue };
                    let mut found = vec![];
                    params_at(p, need, copied_part(need, &s.targs[i]), &mut found, &mut HashSet::new());
                    for q in found {
                        if caller.tparams.contains(&q) && !needs.contains_key(&(s.caller, q, need)) {
                            needs.insert((s.caller, q, need), why.clone());
                            added = true;
                        }
                    }
                }
            }
        }
        if !added {
            break;
        }
    }
    let out = report(p, &needs, &sites, names);
    (out, Needs(needs))
}

fn report(p: &Program, needs: &HashMap<(FnId, u32, Need), Why>, sites: &[Site], names: &Names) -> Vec<Diagnostic> {
    let mut out = vec![];
    for s in sites {
        'site: for (i, &tp) in p.fns[s.callee].tparams.iter().enumerate() {
            for need in NEEDS {
                let Some(why) = needs.get(&(s.callee, tp, need)) else { continue };
                let t = &s.targs[i];
                let bad = match need {
                    Need::Own => holds_view(p, t, &mut HashSet::new()),
                    Need::Copy => crate::moves::uncopyable(p, copied_part(need, t), &mut vec![]),
                };
                if !bad {
                    continue;
                }
                let gname = fn_name(p, s.callee);
                let pname = names.param_name(tp);
                let shown = show(t, names);
                let d = match need {
                    Need::Own => Diagnostic::new(
                        "E0315",
                        format!("`{}` keeps values of `{}`, so `{}` cannot be the view type `{}`", gname, pname, pname, shown),
                        s.span,
                        format!("`{}` is `{}` here, which refers to data owned elsewhere", pname, shown),
                    ),
                    Need::Copy => Diagnostic::new(
                        "E0316",
                        format!("`{}` copies values of `{}`, so `{}` cannot be `{}`", gname, pname, pname, shown),
                        s.span,
                        if crate::moves::uncopyable_by(p, copied_part(need, t), &mut vec![], false) {
                            format!("`{}` is `{}` here, which holds a closure or a task and cannot be copied", pname, shown)
                        } else {
                            format!("`{}` is `{}` here, which has `drop` and cannot be copied", pname, shown)
                        },
                    ),
                };
                out.push(d.related(why.span, why.text.clone()));
                break 'site;
            }
        }
    }
    out
}

/// What a generic function needs of its type parameters because of its own code.
fn direct_needs(p: &Program, fid: FnId, copied: &[bool], needs: &mut HashMap<(FnId, u32, Need), Why>) {
    let f = &p.fns[fid];
    let add = |ty: &Ty, need: Need, span: Span, text: String, needs: &mut HashMap<(FnId, u32, Need), Why>| {
        let mut found = vec![];
        params_at(p, need, ty, &mut found, &mut HashSet::new());
        for q in found {
            if f.tparams.contains(&q) {
                needs.entry((fid, q, need)).or_insert_with(|| Why { span, text: text.clone() });
            }
        }
    };
    // An async closure is an owned closure calling a hidden async function, which takes the
    // closure's parameters and then what it captures.
    let hidden = f.name == "closure";
    if f.is_async {
        for (i, &pid) in f.params.iter().enumerate() {
            let l = &f.locals[pid];
            let at = if hidden { first_use(f, pid).unwrap_or(l.decl) } else { l.decl };
            add(&l.ty, Need::Own, at, format!("the task keeps `{}` until it finishes", l.name), needs);
            if copied.get(i).copied().unwrap_or(false) {
                add(&l.ty, Need::Copy, at, format!("each task gets its own copy of `{}`", l.name), needs);
            }
        }
        add(&f.ret, Need::Own, f.span, "the task keeps its result until it is awaited".into(), needs);
    } else if let Some(caps) = &f.closure {
        for &(id, by_ref) in caps {
            if !by_ref {
                let l = &f.locals[id];
                add(&l.ty, Need::Own, first_use(f, id).unwrap_or(f.span), format!("this closure keeps `{}`", l.name), needs);
            }
        }
    }
    let mut found: Vec<(Ty, Need, Span, String)> = vec![];
    ir::walk_block(&f.body, &mut |e| match &e.kind {
        K::Builtin(Builtin::Copy, args) if !args.is_empty() => {
            // `.copy()` of a handle copies the object it points at.
            let t = match &args[0].expr.ty {
                Ty::Shared(inner, _) => (**inner).clone(),
                t => t.clone(),
            };
            found.push((t, Need::Copy, e.span, "copied here".into()));
        }
        K::Builtin(Builtin::ListFilled, args) if !args.is_empty() => {
            found.push((args[0].expr.ty.clone(), Need::Copy, e.span, "`List.filled` copies its value".into()));
        }
        K::Builtin(Builtin::ListExtend, args) if !args.is_empty() => {
            if let Ty::List(el) = &args[0].expr.ty {
                found.push(((**el).clone(), Need::Copy, e.span, "`extend` copies the elements".into()));
            }
        }
        // The copies an async function's task keeps of its arguments.
        K::Call(g, _, args, _) if p.fns[*g].is_async => {
            for a in args {
                if let K::Builtin(Builtin::Copy, inner) = &a.expr.kind {
                    let it = match inner.first().map(|x| &x.expr.kind) {
                        Some(K::Local(id)) => format!("`{}`", f.locals[*id].name),
                        _ => "this".to_string(),
                    };
                    let what = if p.fns[*g].name == "closure" {
                        format!("each task the closure starts gets its own copy of {}", it)
                    } else {
                        format!("the task `{}` starts gets its own copy of {}", p.fns[*g].name, it)
                    };
                    for x in found.iter_mut().filter(|x| x.1 == Need::Copy && x.2 == a.expr.span) {
                        x.3 = what.clone();
                    }
                }
            }
        }
        K::SharedNew(b) => found.push((b.ty.clone(), Need::Own, e.span, "a `shared` value keeps it".into())),
        K::Coerce(Coerce::ToAny(i), b) => {
            if let Ty::Boxed(inner) = &b.ty {
                let iname = &p.interfaces[*i].name;
                found.push(((**inner).clone(), Need::Copy, e.span, format!("boxed as `any {}` here, and a `Box<any {}>` can be copied", iname, iname)));
            }
        }
        _ => {}
    });
    for (t, need, span, text) in found {
        add(&t, need, span, text, needs);
    }
}

/// The function's name as written; a closure is named by the function it is in.
fn fn_name(p: &Program, f: FnId) -> String {
    p.fns[f].name.clone()
}

/// What copying a value of `t` copies: `x.copy()` on a `shared` handle in generic code makes
/// a new object with a copy of the value, as `handle.copy()` does.
fn copied_part(need: Need, t: &Ty) -> &Ty {
    match t {
        Ty::Shared(inner, _) if need == Need::Copy => inner,
        _ => t,
    }
}

/// Where a closure first uses one of its captures.
fn first_use(f: &ir::Function, id: usize) -> Option<Span> {
    let mut at: Option<Span> = None;
    ir::walk_block(&f.body, &mut |e| {
        if let K::Local(l) = e.kind {
            if l == id && at.map(|a| e.span.lo < a.lo).unwrap_or(true) {
                at = Some(e.span);
            }
        }
    });
    at
}

/// The type parameters in `t` that would break `need` if they stood for a view (for `Own`) or
/// for a type that cannot be copied (for `Copy`).
fn params_at(p: &Program, need: Need, t: &Ty, out: &mut Vec<u32>, seen: &mut HashSet<(bool, usize)>) {
    let go = |t: &Ty, out: &mut Vec<u32>, seen: &mut HashSet<(bool, usize)>| params_at(p, need, t, out, seen);
    match t {
        Ty::Param(n) => {
            if !out.contains(n) {
                out.push(*n);
            }
        }
        Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) => go(e, out, seen),
        // A handle is copied as a handle, but what it points at is kept as long as it is.
        Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) if need == Need::Own => go(e, out, seen),
        Ty::Result(a, b) | Ty::Map(a, b) => {
            go(a, out, seen);
            go(b, out, seen);
        }
        Ty::Tuple(ts) => {
            for t in ts {
                go(t, out, seen);
            }
        }
        Ty::Struct(id) => {
            if seen.insert((true, *id)) {
                for f in &p.structs[*id].fields {
                    go(&f.ty, out, seen);
                }
                // A copy copies the fields, so a type argument found only behind a handle or a
                // pointer (`Inst<C> { cell: shared mut Holder<C> }`) is never copied.
                if let (Some((_, args)), Need::Own) = (&p.structs[*id].template, need) {
                    for a in args {
                        go(a, out, seen);
                    }
                }
            }
        }
        Ty::Enum(id) => {
            if seen.insert((false, *id)) {
                for v in &p.enums[*id].variants {
                    for f in &v.fields {
                        go(&f.ty, out, seen);
                    }
                }
                if let (Some((_, args)), Need::Own) = (&p.enums[*id].template, need) {
                    for a in args {
                        go(a, out, seen);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Whether a value of `t` refers to data owned elsewhere, whatever its type parameters are.
fn holds_view(p: &Program, t: &Ty, seen: &mut HashSet<(bool, usize)>) -> bool {
    match t {
        Ty::Str | Ty::Slice(_) => true,
        Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) | Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) => holds_view(p, e, seen),
        Ty::Result(a, b) | Ty::Map(a, b) => holds_view(p, a, seen) || holds_view(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| holds_view(p, t, seen)),
        Ty::Struct(id) => seen.insert((true, *id)) && p.structs[*id].fields.iter().any(|f| holds_view(p, &f.ty, seen)),
        Ty::Enum(id) => seen.insert((false, *id)) && p.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| holds_view(p, &f.ty, seen))),
        _ => false,
    }
}
