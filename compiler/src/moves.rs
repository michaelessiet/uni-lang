//! The move checker: reports any use of a value after it was moved (E0301).
//! Runs on the typed IR, one function at a time, with no annotations.

use crate::ast::ParamMode;
use crate::types::Ty;
use crate::diag::{edit, Diagnostic};
use crate::ir::{self, ExprKind as K, Function, LocalId, Program};
use crate::source::{Source, Span};

/// Moves into a closure that stores what it captures.
const CLOSURE: &str = "a closure that keeps it";

#[derive(Clone, Debug)]
struct Moved {
    at: Span,
    into: Option<LocalId>,
    into_fn: Option<String>,
    /// `.copy()` works on it: it holds no closure or task.
    copyable: bool,
}

fn uncopyable(p: &Program, t: &Ty, seen: &mut Vec<usize>) -> bool {
    match t {
        Ty::Fn(..) | Ty::Task(_) => true,
        Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) => uncopyable(p, e, seen),
        Ty::Result(a, b) | Ty::Map(a, b) => uncopyable(p, a, seen) || uncopyable(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| uncopyable(p, t, seen)),
        Ty::Struct(id) => {
            if seen.contains(id) {
                return false;
            }
            seen.push(*id);
            p.structs[*id].fields.iter().any(|f| uncopyable(p, &f.ty, seen))
        }
        Ty::Enum(id) => {
            if seen.contains(&(usize::MAX - id)) {
                return false;
            }
            seen.push(usize::MAX - id);
            p.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| uncopyable(p, &f.ty, seen)))
        }
        _ => false,
    }
}

/// A path from a local through fields: `x.a.b` is `x` with `[a, b]`. The empty path is the whole local.
type Path = Vec<u32>;

#[derive(Clone)]
struct State {
    /// For each local, the parts of it that have been moved out.
    moved: Vec<Vec<(Path, Moved)>>,
    dead: bool,
}

/// One path is part of the other, so using one touches the other.
fn overlaps(a: &[u32], b: &[u32]) -> bool {
    a.iter().zip(b).all(|(x, y)| x == y)
}

struct Mc<'a> {
    p: &'a Program,
    f: &'a Function,
    src: &'a Source,
    reported: Vec<bool>,
    diags: Vec<Diagnostic>,
}

pub fn check(p: &Program, src: &Source) -> Vec<Diagnostic> {
    let mut out = vec![];
    for f in &p.fns {
        let mut mc = Mc { p, f, src, reported: vec![false; f.locals.len()], diags: vec![] };
        let mut st = State { moved: vec![vec![]; f.locals.len()], dead: false };
        mc.block(&f.body, &mut st);
        out.extend(mc.diags);
    }
    out
}

fn merge(a: &State, b: &State) -> State {
    if a.dead {
        return b.clone();
    }
    if b.dead {
        return a.clone();
    }
    let moved = a
        .moved
        .iter()
        .zip(&b.moved)
        .map(|(x, y)| {
            let mut out = x.clone();
            for (p, m) in y {
                if !out.iter().any(|(q, _)| q == p) {
                    out.push((p.clone(), m.clone()));
                }
            }
            out
        })
        .collect();
    State { moved, dead: false }
}

/// The local and field path a place expression names.
fn path_of(e: &ir::Expr) -> Option<(LocalId, Path)> {
    let (seg, base) = match &e.kind {
        K::Local(id) => return Some((*id, vec![])),
        K::Field(b, i) => (*i as u32, b),
        K::TupleField(b, i) => (0x1_0000 | *i as u32, b),
        K::ErrorMessage(b) => (0xF_0000, b),
        K::Unwrap(b) => (0xF_0001, b),
        K::Coerce(ir::Coerce::BoxDeref, b) => (0xF_0002, b),
        _ => return None,
    };
    let (id, mut path) = path_of(base)?;
    path.push(seg);
    Some((id, path))
}

impl<'a> Mc<'a> {
    fn block(&mut self, b: &ir::Block, st: &mut State) {
        for s in &b.stmts {
            self.stmt(s, st);
        }
    }

    fn line(&self, s: Span) -> usize {
        self.src.line_col(s.lo).0
    }

    fn use_local(&mut self, id: LocalId, path: &[u32], span: Span, st: &State) {
        if st.dead {
            return;
        }
        let Some((mpath, m)) = st.moved[id].iter().find(|(p, _)| overlaps(p, path)) else { return };
        let whole = mpath.is_empty();
        if self.reported[id] {
            return;
        }
        self.reported[id] = true;
        let name = self.f.locals[id].name.clone();
        let note = match (&m.into, &m.into_fn) {
            (_, Some(f)) if f == CLOSURE => "moved into a closure here, which keeps it".to_string(),
            (Some(l), _) => format!("moved into `{}` here", self.f.locals[*l].name),
            (None, Some(f)) => format!("moved into `{}` here", f),
            _ => "moved here".to_string(),
        };
        let mut d = Diagnostic::new("E0301", format!("`{}` was moved and can no longer be used", name), span, "used here after the move")
            .related(m.at, note);
        if let (Some(l), true) = (m.into, whole) {
            let new_owner = self.f.locals[l].name.clone();
            if st.moved[l].is_empty() && self.src.slice(span) == name {
                d = d.suggestion(
                    format!("use the new owner: change `{}` to `{}` on line {}", name, new_owner, self.line(span)),
                    vec![edit(span, new_owner)],
                );
            }
        }
        let moved_text = self.src.slice(m.at).to_string();
        if m.into_fn.as_deref() == Some(CLOSURE) || !m.copyable {
            // Copying inside the closure would still move the original into it.
            self.diags.push(d);
            return;
        }
        d = d.suggestion(
            format!("keep both: change `{}` to `{}.copy()` on line {}", moved_text, moved_text, self.line(m.at)),
            vec![edit(m.at, format!("{}.copy()", moved_text))],
        );
        self.diags.push(d);
    }

    fn do_move(&mut self, inner: &ir::Expr, st: &mut State, into: Option<LocalId>, into_fn: Option<String>) {
        if st.dead {
            return;
        }
        if let Some((id, path)) = path_of(inner) {
            if !st.moved[id].iter().any(|(p, _)| overlaps(p, &path)) {
                st.moved[id].push((path, Moved { at: inner.span, into, into_fn, copyable: !uncopyable(self.p, &inner.ty, &mut vec![]) }));
            }
        }
    }

    fn consumed(&mut self, e: &ir::Expr, st: &mut State, into: Option<LocalId>, into_fn: Option<String>) {
        if let K::Move(inner) = &e.kind {
            self.expr(inner, st);
            self.do_move(inner, st, into, into_fn);
        } else {
            self.expr(e, st);
        }
    }

    fn looped(&mut self, st: &mut State, mut body: impl FnMut(&mut Self, &mut State)) {
        // Twice, so that a move in one iteration is seen by the next.
        let before = st.clone();
        let mut s1 = st.clone();
        body(self, &mut s1);
        let mut s2 = merge(&before, &s1);
        s2.dead = false;
        body(self, &mut s2);
        *st = merge(&before, &s2);
        st.dead = before.dead;
    }

    fn stmt(&mut self, s: &ir::Stmt, st: &mut State) {
        match s {
            ir::Stmt::Let { local, init } => {
                self.consumed(init, st, Some(*local), None);
                if !st.dead {
                    st.moved[*local].clear();
                }
            }
            ir::Stmt::LetTuple { locals, init, .. } => {
                self.consumed(init, st, None, None);
                for l in locals.iter().flatten() {
                    st.moved[*l].clear();
                }
            }
            ir::Stmt::Discard(e) | ir::Stmt::Expr(e) => self.consumed(e, st, None, None),
            ir::Stmt::Assign { place, op, value, .. } => {
                let into = if let K::Local(id) = place.kind { Some(id) } else { None };
                self.consumed(value, st, into, None);
                match (path_of(place), op) {
                    // Assigning a new value makes that part usable again.
                    (Some((id, path)), None) => {
                        if !st.dead {
                            st.moved[id].retain(|(p, _)| !p.starts_with(&path));
                        }
                        if !path.is_empty() {
                            // The rest of the value must still be there.
                            let parent = &path[..path.len() - 1];
                            if st.moved[id].iter().any(|(p, _)| p.len() <= parent.len() && parent.starts_with(p)) {
                                self.use_local(id, parent, place.span, st);
                            }
                        }
                    }
                    _ => self.expr(place, st),
                }
            }
            ir::Stmt::If { cond, then, els } => {
                let mut binding = None;
                match cond {
                    ir::Cond::Bool(c) => self.expr(c, st),
                    ir::Cond::Some { local, opt } => {
                        self.expr(opt, st);
                        binding = *local;
                    }
                }
                let mut a = st.clone();
                if let Some(l) = binding {
                    a.moved[l].clear();
                }
                self.block(then, &mut a);
                let mut b = st.clone();
                if let Some(e) = els {
                    self.block(e, &mut b);
                }
                *st = merge(&a, &b);
            }
            ir::Stmt::While { cond, body } => self.looped(st, |mc, s| {
                mc.expr(cond, s);
                mc.block(body, s);
            }),
            ir::Stmt::ForRange { lo, hi, step, body, .. } => {
                self.expr(lo, st);
                self.expr(hi, st);
                if let Some(s) = step {
                    self.expr(s, st);
                }
                self.looped(st, |mc, s| mc.block(body, s));
            }
            ir::Stmt::ForEach { seq, body, .. } => {
                self.expr(seq, st);
                self.looped(st, |mc, s| mc.block(body, s));
            }
            ir::Stmt::ForSource { source, seq, body, .. } => {
                if let ir::IterSource::Split(sep) = source {
                    self.expr(sep, st);
                }
                self.expr(seq, st);
                self.looped(st, |mc, s| mc.block(body, s));
            }
            ir::Stmt::Block(b) => self.block(b, st),
            // Checked where it is written: it may only use what is still there then.
            ir::Stmt::Defer(e) => self.expr(e, st),
            ir::Stmt::Match(m) => self.match_(m, st),
            ir::Stmt::Return(e) => {
                if let Some(e) = e {
                    self.consumed(e, st, None, None);
                }
                st.dead = true;
            }
            ir::Stmt::Await { dest, task, .. } => {
                self.consumed(task, st, None, None);
                if let Some(d) = dest {
                    if !st.dead {
                        st.moved[*d].clear();
                    }
                }
            }
            ir::Stmt::Break | ir::Stmt::Continue => st.dead = true,
            ir::Stmt::Assert(e, _) => self.expr(e, st),
        }
    }

    fn match_(&mut self, m: &ir::Match, st: &mut State) {
        self.expr(&m.scrut, st);
        let mut out: Option<State> = None;
        for arm in &m.arms {
            let mut s = st.clone();
            match &arm.body {
                ir::ArmBody::Block(b) => self.block(b, &mut s),
                ir::ArmBody::Expr(e) => self.consumed(e, &mut s, None, None),
            }
            out = Some(match out {
                None => s,
                Some(o) => merge(&o, &s),
            });
        }
        if let Some(o) = out {
            *st = o;
        }
    }

    fn expr(&mut self, e: &ir::Expr, st: &mut State) {
        if let Some((id, path)) = path_of(e) {
            self.use_local(id, &path, e.span, st);
            return;
        }
        match &e.kind {
            K::Move(inner) => {
                self.expr(inner, st);
                self.do_move(inner, st, None, None);
            }
            K::Interp(parts) => {
                for p in parts {
                    if let ir::IPart::Expr(x, _) = p {
                        self.expr(x, st);
                    }
                }
            }
            K::Field(b, _)
            | K::ErrorMessage(b)
            | K::TupleField(b, _)
            | K::Len(b)
            | K::Unary(_, b)
            | K::Cast(b)
            | K::Coerce(_, b)
            | K::Try(b)
            | K::Unwrap(b)
            | K::ErrorNew(b)
            | K::WeakNew(b)
            | K::AddrOf(b)
            | K::Deref(b)
            | K::HandleCopy(b, _) => {
                self.expr(b, st)
            }
            K::Index(a, b) | K::Binary(_, a, b) | K::Range(a, b) => {
                self.expr(a, st);
                self.expr(b, st);
            }
            K::SliceRange(a, b, c, _) => {
                self.expr(a, st);
                self.expr(b, st);
                self.expr(c, st);
            }
            K::SharedNew(b) | K::Await(b) => self.consumed(b, st, None, None),
            K::Closure(c) => {
                for x in &c.captures {
                    self.consumed(x, st, None, Some(CLOSURE.to_string()));
                }
            }
            K::CallValue(f, args) => {
                self.expr(f, st);
                for a in args {
                    self.expr(a, st);
                }
            }
            K::Iter(l) => {
                if let ir::IterSource::Split(sep) = &l.source {
                    self.expr(sep, st);
                }
                self.expr(&l.seq, st);
                // The steps run once per element.
                self.looped(st, |mc, s| {
                    for stage in &l.stages {
                        if let Some(b) = &stage.body {
                            mc.consumed(b, s, None, None);
                        }
                    }
                    if let Some(b) = &l.body {
                        mc.expr(b, s);
                    }
                });
            }
            K::IfaceCall(_, args) | K::DynCall(_, _, args) | K::CCall(_, args) => {
                for a in args {
                    self.consumed(&a.expr, st, None, None);
                }
            }
            K::Call(fid, _, args) => {
                let fname = self.p.fns[*fid].name.clone();
                for a in args {
                    let into = if a.mode == ParamMode::Own { Some(fname.clone()) } else { None };
                    self.consumed(&a.expr, st, None, into);
                }
            }
            K::Builtin(_, args) => {
                for a in args {
                    self.consumed(&a.expr, st, None, None);
                }
            }
            K::Coalesce(a, b, _) => {
                self.consumed(a, st, None, None);
                self.consumed(b, st, None, None);
            }
            K::If(c, a, b) => {
                self.expr(c, st);
                let mut s1 = st.clone();
                self.consumed(a, &mut s1, None, None);
                let mut s2 = st.clone();
                self.consumed(b, &mut s2, None, None);
                *st = merge(&s1, &s2);
            }
            K::Match(m) => self.match_(m, st),
            K::Block(b, tail) => {
                self.block(b, st);
                if let Some(t) = tail {
                    self.consumed(t, st, None, None);
                }
            }
            K::StructLit(_, items) | K::Variant(_, _, items) | K::Tuple(items) | K::Array(items) | K::ListLit(items) => {
                for i in items {
                    self.consumed(i, st, None, None);
                }
            }
            _ => {}
        }
    }
}
