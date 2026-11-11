//! The move checker: reports any use of a value after it was moved (E0301).
//! Runs on the typed IR, one function at a time, with no annotations.

use crate::ast::ParamMode;
use crate::diag::{edit, Diagnostic};
use crate::ir::{self, ExprKind as K, Function, LocalId, Program};
use crate::source::{Source, Span};

#[derive(Clone, Debug)]
struct Moved {
    at: Span,
    into: Option<LocalId>,
    into_fn: Option<String>,
}

#[derive(Clone)]
struct State {
    moved: Vec<Option<Moved>>,
    dead: bool,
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
        let mut st = State { moved: vec![None; f.locals.len()], dead: false };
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
    let moved = a.moved.iter().zip(&b.moved).map(|(x, y)| x.clone().or_else(|| y.clone())).collect();
    State { moved, dead: false }
}

fn root_local(e: &ir::Expr) -> Option<LocalId> {
    match &e.kind {
        K::Local(id) => Some(*id),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Coerce(ir::Coerce::BoxDeref, b) => root_local(b),
        _ => None,
    }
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

    fn use_local(&mut self, id: LocalId, span: Span, st: &State) {
        if st.dead {
            return;
        }
        let Some(m) = &st.moved[id] else { return };
        if self.reported[id] {
            return;
        }
        self.reported[id] = true;
        let name = self.f.locals[id].name.clone();
        let note = match (&m.into, &m.into_fn) {
            (Some(l), _) => format!("moved into `{}` here", self.f.locals[*l].name),
            (None, Some(f)) => format!("moved into `{}` here", f),
            _ => "moved here".to_string(),
        };
        let mut d = Diagnostic::new("E0301", format!("`{}` was moved and can no longer be used", name), span, "used here after the move")
            .related(m.at, note);
        if let Some(l) = m.into {
            let new_owner = self.f.locals[l].name.clone();
            if st.moved[l].is_none() && self.src.slice(span) == name {
                d = d.suggestion(
                    format!("use the new owner: change `{}` to `{}` on line {}", name, new_owner, self.line(span)),
                    vec![edit(span, new_owner)],
                );
            }
        }
        let moved_text = self.src.slice(m.at).to_string();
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
        if let Some(id) = root_local(inner) {
            if st.moved[id].is_none() {
                st.moved[id] = Some(Moved { at: inner.span, into, into_fn });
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
                    st.moved[*local] = None;
                }
            }
            ir::Stmt::LetTuple { locals, init, .. } => {
                self.consumed(init, st, None, None);
                for l in locals.iter().flatten() {
                    st.moved[*l] = None;
                }
            }
            ir::Stmt::Discard(e) | ir::Stmt::Expr(e) => self.consumed(e, st, None, None),
            ir::Stmt::Assign { place, op, value, .. } => {
                let into = if let K::Local(id) = place.kind { Some(id) } else { None };
                self.consumed(value, st, into, None);
                match (&place.kind, op) {
                    (K::Local(id), None) => {
                        if !st.dead {
                            st.moved[*id] = None;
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
                    a.moved[l] = None;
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
            ir::Stmt::Match(m) => self.match_(m, st),
            ir::Stmt::Return(e) => {
                if let Some(e) = e {
                    self.consumed(e, st, None, None);
                }
                st.dead = true;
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
        match &e.kind {
            K::Local(id) => self.use_local(*id, e.span, st),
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
            K::Field(b, _) | K::ErrorMessage(b) | K::TupleField(b, _) | K::Len(b) | K::Unary(_, b) | K::Cast(b) | K::Coerce(_, b) | K::Try(b) | K::Unwrap(b) | K::ErrorNew(b) => {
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
            K::Call(fid, args) => {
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
