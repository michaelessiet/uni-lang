//! The move and view checker. It reports any use of a value after it was moved (E0301), any
//! use of a view after the data it points into was changed or moved (E0308), a change to a
//! sequence while a `for` loop goes through it (E0309), and a call that changes a value while
//! another argument points into it (E0208).
//! Runs on the typed IR, one function at a time, with no annotations.

use std::collections::{HashMap, HashSet};

use crate::ast::{BinOp, ParamMode};
use crate::check::is_view_type;
use crate::diag::{edit, Diagnostic};
use crate::ir::{self, Builtin, Coerce, ExprKind as K, Function, FnId, LocalId, LocalKind, Program};
use crate::source::{Source, Span};
use crate::types::Ty;

/// Moves into a closure that stores what it captures.
const CLOSURE: &str = "a closure that keeps it";

#[derive(Clone, Debug, PartialEq)]
struct Moved {
    at: Span,
    into: Option<LocalId>,
    into_fn: Option<String>,
    /// `.copy()` works on it: it holds no closure or task.
    copyable: bool,
}

pub(crate) fn uncopyable(p: &Program, t: &Ty, seen: &mut Vec<usize>) -> bool {
    uncopyable_by(p, t, seen, true)
}

/// Whether a value of `t` holds a closure or a task, or with `drops`, a value of a type with
/// `drop` and no `copy`.
pub(crate) fn uncopyable_by(p: &Program, t: &Ty, seen: &mut Vec<usize>, drops: bool) -> bool {
    let uncopyable = |p: &Program, t: &Ty, seen: &mut Vec<usize>| uncopyable_by(p, t, seen, drops);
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
            let s = &p.structs[*id];
            if drops && s.has_drop() {
                return !s.methods.contains_key("copy");
            }
            s.fields.iter().any(|f| uncopyable(p, &f.ty, seen))
        }
        Ty::Enum(id) => {
            if seen.contains(&(usize::MAX - id)) {
                return false;
            }
            seen.push(usize::MAX - id);
            let e = &p.enums[*id];
            if drops && e.has_drop() {
                return !e.methods.contains_key("copy");
            }
            e.variants.iter().any(|v| v.fields.iter().any(|f| uncopyable(p, &f.ty, seen)))
        }
        _ => false,
    }
}

/// A path from a local through fields: `x.a.b` is `x` with `[a, b]`. The empty path is the whole local.
type Path = Vec<u32>;

/// Data that a view points into: a local, or the part of it under a path of fields.
#[derive(Clone, Debug, PartialEq)]
struct Borrow {
    root: LocalId,
    path: Path,
    /// Inside an element of the list or array at `path`, not the sequence itself.
    deep: bool,
}

/// Why a view can no longer be used: its owner was changed or moved.
#[derive(Clone, Debug, PartialEq)]
struct Stale {
    at: Span,
    owner: LocalId,
    moved: bool,
    why: Why,
}

/// What ended a view. A mutable view (`mut x = place`, a `for mut` element, a `mut`
/// binding) also ends when its owner is used in any other way, and, when it points into a
/// `shared mut` object, at an `await`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    Change,
    /// The owner was used directly; by the declaration of this other mutable view, if any.
    Use(Option<LocalId>),
    Await,
}

/// A value for each local of a function, held in chunks that copies of a state share until one
/// of them changes a chunk. A state is copied at every branch and loop and compared at every
/// loop, so with plain vectors a long function cost the square of its number of locals.
#[derive(Clone)]
struct Locals<T> {
    chunks: Vec<std::rc::Rc<Vec<T>>>,
    len: usize,
}

const CHUNK: usize = 32;

impl<T: Clone + PartialEq> Locals<T> {
    fn new(len: usize, value: T) -> Locals<T> {
        let chunks = (0..len.div_ceil(CHUNK)).map(|c| std::rc::Rc::new(vec![value.clone(); CHUNK.min(len - c * CHUNK)])).collect();
        Locals { chunks, len }
    }


    /// Sets a value, leaving its chunk shared when the value is already that.
    fn set(&mut self, i: usize, value: T) {
        if self[i] != value {
            self[i] = value;
        }
    }

    /// Each pair of values of `a` and `b` combined by `f`, which must give `x` for `f(x, x)`:
    /// a chunk the two share is kept as it is.
    fn zip_with(a: &Locals<T>, b: &Locals<T>, f: impl Fn(&T, &T) -> T) -> Locals<T> {
        let chunks = a
            .chunks
            .iter()
            .zip(&b.chunks)
            .map(|(x, y)| {
                if std::rc::Rc::ptr_eq(x, y) {
                    return x.clone();
                }
                // A result equal to either side keeps that side's chunk, so that it is still
                // shared with the states it came from.
                let v: Vec<T> = x.iter().zip(y.iter()).map(|(p, q)| f(p, q)).collect();
                if v == **x {
                    x.clone()
                } else if v == **y {
                    y.clone()
                } else {
                    std::rc::Rc::new(v)
                }
            })
            .collect();
        Locals { chunks, len: a.len }
    }
}

impl<T> std::ops::Index<usize> for Locals<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        &self.chunks[i / CHUNK][i % CHUNK]
    }
}

impl<T: Clone> std::ops::IndexMut<usize> for Locals<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        &mut std::rc::Rc::make_mut(&mut self.chunks[i / CHUNK])[i % CHUNK]
    }
}

impl<T: PartialEq> PartialEq for Locals<T> {
    fn eq(&self, other: &Locals<T>) -> bool {
        self.len == other.len && self.chunks.iter().zip(&other.chunks).all(|(x, y)| std::rc::Rc::ptr_eq(x, y) || x == y)
    }
}

#[derive(Clone, PartialEq)]
struct State {
    /// For each local, the parts of it that have been moved out.
    moved: Locals<Vec<(Path, Moved)>>,
    /// For each view, what it points into.
    borrows: Locals<Vec<Borrow>>,
    /// For each view, the views it was made from, with the part of each it points into. A
    /// change made through a view leaves those usable, and a use of another part of one of
    /// them leaves it usable.
    via: Locals<Vec<Borrow>>,
    /// For each view, the change to its owner that ended it.
    stale: Locals<Option<Stale>>,
    /// For each `for` loop being run, innermost last: a change to its sequence in this pass.
    loops: Vec<Option<Stale>>,
    dead: bool,
}

/// The states that leave a loop's body early.
#[derive(Default)]
struct Jumps {
    continues: Option<State>,
    breaks: Option<State>,
}

/// What is known across functions: closures are checked after the function that makes them.
#[derive(Default)]
struct Shared {
    /// For each closure, the captures (by position) that it may change.
    changes: HashMap<FnId, Vec<usize>>,
    /// For each closure, pairs of its capture locals: the first is a view into the second.
    aliases: HashMap<FnId, Vec<(LocalId, LocalId)>>,
    queue: Vec<FnId>,
    queued: HashSet<FnId>,
}

/// One path is part of the other, so using one touches the other.
fn overlaps(a: &[u32], b: &[u32]) -> bool {
    a.iter().zip(b).all(|(x, y)| x == y)
}

struct Mc<'a> {
    p: &'a Program,
    f: &'a Function,
    src: &'a Source,
    shared: &'a mut Shared,
    /// Only finding which captures this closure changes; nothing is reported.
    quiet: bool,
    reported: Vec<bool>,
    reported_stale: Vec<bool>,
    /// Where each view declared with `const` or `var` gets its value, for the suggested fix.
    init: Vec<Option<Span>>,
    jumps: Vec<Jumps>,
    /// The sequences of the `for` loops being run, innermost last.
    seqs: Vec<(Vec<Borrow>, Span)>,
    in_defer: bool,
    /// For each call whose arguments are being worked out, innermost last: what the
    /// arguments so far point into. The same for the operands of an operator and the parts
    /// of a tuple or list, which are marked.
    arg_views: Vec<Vec<(Vec<Borrow>, Span, bool)>>,
    changed_captures: Vec<usize>,
    diags: Vec<Diagnostic>,
    /// The mutable view whose place is being worked out, if any.
    binding: Option<LocalId>,
    /// For each local, whether it is a mutable view into a `shared mut` object.
    into_shared: Vec<bool>,
    /// For each block being checked, innermost last: the views its `defer`s use, which must
    /// still be good when the block exits.
    defers: Vec<Vec<(Vec<LocalId>, Span, ir::Expr)>>,
    /// For each loop being checked: how many blocks were open when it started.
    loop_defers: Vec<usize>,
    /// The uses being checked are those of deferred expressions, as the block exits.
    exiting: bool,
    /// The function's mutable views.
    exclusives: Vec<LocalId>,
    /// The locals that may point into others: views, locals held by pointer, and the
    /// closure's captures that alias others. No other local ever has a borrow, so a change
    /// looks only at these.
    pointers: Vec<LocalId>,
}

/// Checks one function; returns what it reports and the captures it may change.
fn analyze(p: &Program, src: &Source, fid: FnId, shared: &mut Shared, quiet: bool) -> (Vec<Diagnostic>, Vec<usize>) {
    let f = &p.fns[fid];
    let n = f.locals.len();
    let mut st = State { moved: Locals::new(n, vec![]), borrows: Locals::new(n, vec![]), via: Locals::new(n, vec![]), stale: Locals::new(n, None), loops: vec![], dead: false };
    let mut pointers: Vec<LocalId> = (0..n).filter(|&i| f.locals[i].by_ref || f.locals[i].kind == LocalKind::View || is_view_type(&f.locals[i].ty)).collect();
    for (view, owner) in shared.aliases.get(&fid).cloned().unwrap_or_default() {
        st.borrows[view].push(Borrow { root: owner, path: vec![], deep: true });
        pointers.push(view);
    }
    pointers.sort_unstable();
    pointers.dedup();
    let mut mc = Mc {
        p,
        f,
        src,
        shared,
        quiet,
        reported: vec![false; n],
        reported_stale: vec![false; n],
        init: vec![None; n],
        jumps: vec![],
        seqs: vec![],
        in_defer: false,
        arg_views: vec![],
        changed_captures: vec![],
        diags: vec![],
        binding: None,
        into_shared: vec![false; n],
        defers: vec![],
        loop_defers: vec![],
        exiting: false,
        exclusives: (0..n).filter(|&i| f.locals[i].by_ref && f.locals[i].mutable && matches!(f.locals[i].kind, LocalKind::View | LocalKind::Owning)).collect(),
        pointers,
    };
    mc.block(&f.body, &mut st);
    (mc.diags, mc.changed_captures)
}

pub fn check(p: &Program, src: &Source) -> Vec<Diagnostic> {
    let mut out = vec![];
    let mut shared = Shared::default();
    for (fid, f) in p.fns.iter().enumerate() {
        if f.closure.is_none() {
            out.extend(analyze(p, src, fid, &mut shared, false).0);
        }
    }
    // Closures, each after the function that makes it, which says what its captures share.
    let mut done = HashSet::new();
    loop {
        let next = match shared.queue.pop() {
            Some(fid) => fid,
            None => match (0..p.fns.len()).find(|i| p.fns[*i].closure.is_some() && !done.contains(i)) {
                Some(fid) => fid,
                None => break,
            },
        };
        if done.insert(next) {
            out.extend(analyze(p, src, next, &mut shared, false).0);
        }
    }
    out
}

fn union<T: Clone + PartialEq>(a: &[T], b: &[T]) -> Vec<T> {
    let mut out = a.to_vec();
    for x in b {
        if !out.contains(x) {
            out.push(x.clone());
        }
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
    let moved = Locals::zip_with(&a.moved, &b.moved, |x, y| {
        let mut out = x.clone();
        for (p, m) in y {
            if !out.iter().any(|(q, _)| q == p) {
                out.push((p.clone(), m.clone()));
            }
        }
        out
    });
    State {
        moved,
        borrows: Locals::zip_with(&a.borrows, &b.borrows, |x, y| if y.is_empty() { x.clone() } else { union(x, y) }),
        via: Locals::zip_with(&a.via, &b.via, |x, y| if y.is_empty() { x.clone() } else { union(x, y) }),
        stale: Locals::zip_with(&a.stale, &b.stale, |x, y| x.clone().or_else(|| y.clone())),
        loops: a.loops.iter().zip(&b.loops).map(|(x, y)| x.clone().or_else(|| y.clone())).collect(),
        dead: false,
    }
}

fn merge_into(slot: &mut Option<State>, st: &State) {
    *slot = Some(match slot.take() {
        None => st.clone(),
        Some(o) => merge(&o, st),
    });
}

/// The local a place expression is part of, with the path of fields down to it. Unlike
/// `path_of`, this follows elements, slices and the values of a map.
fn place_of(e: &ir::Expr) -> Option<Borrow> {
    let (seg, base) = match &e.kind {
        K::Local(id) => return Some(Borrow { root: *id, path: vec![], deep: false }),
        K::Field(b, i) => (*i as u32, b),
        K::TupleField(b, i) => (0x1_0000 | *i as u32, b),
        K::ErrorMessage(b) => (0xF_0000, b),
        K::Unwrap(b) => (0xF_0001, b),
        K::Coerce(Coerce::BoxDeref, b) => (0xF_0002, b),
        K::Coerce(Coerce::SharedDeref, b) => (0xF_0003, b),
        K::Index(b, _) => {
            if matches!(b.ty, Ty::Ptr(_)) {
                return None;
            }
            let mut p = place_of(b)?;
            p.deep = true;
            return Some(p);
        }
        K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, args) => {
            let mut p = place_of(&args[0].expr)?;
            p.deep = true;
            return Some(p);
        }
        // The same data, seen as a view.
        K::SliceRange(b, _, _, _) | K::Coerce(Coerce::StrView | Coerce::ListSlice | Coerce::ArraySlice | Coerce::Views, b) => return place_of(b),
        K::Builtin(Builtin::StrTrim, args) => return place_of(&args[0].expr),
        _ => return None,
    };
    let mut p = place_of(base)?;
    if !p.deep {
        p.path.push(seg);
    }
    Some(p)
}

/// The locals a pattern binds, each with the path from the matched value to its part, so
/// that two bindings of one pattern are known to be separate.
fn pat_binds(p: &ir::Pat, path: &mut Path, out: &mut Vec<(LocalId, Path)>) {
    let mut inside = |seg: u32, a: &ir::Pat, path: &mut Path| {
        path.push(seg);
        pat_binds(a, path, out);
        path.pop();
    };
    match p {
        ir::Pat::Bind(id) => out.push((*id, path.clone())),
        ir::Pat::Variant { index, args, .. } => {
            for (k, a) in args.iter().enumerate() {
                inside(0x2_0000 | ((*index as u32) << 8) | k as u32, a, path);
            }
        }
        ir::Pat::Tuple(args) => {
            for (k, a) in args.iter().enumerate() {
                inside(0x1_0000 | k as u32, a, path);
            }
        }
        ir::Pat::Some(a) => inside(0xF_0001, a, path),
        ir::Pat::Ok(a) => inside(0xF_0004, a, path),
        ir::Pat::Err(a) => inside(0xF_0005, a, path),
        ir::Pat::Deref(a) => inside(0xF_0002, a, path),
        _ => {}
    }
}

/// What an expression's value points into.
#[derive(Default)]
struct Refs {
    borrows: Vec<Borrow>,
    via: Vec<Borrow>,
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
        K::Coerce(ir::Coerce::SharedDeref, b) => (0xF_0003, b),
        _ => return None,
    };
    let (id, mut path) = path_of(base)?;
    path.push(seg);
    Some((id, path))
}

impl<'a> Mc<'a> {
    fn block(&mut self, b: &ir::Block, st: &mut State) {
        self.defers.push(vec![]);
        for s in &b.stmts {
            self.stmt(s, st);
        }
        let mine = self.defers.pop().unwrap_or_default();
        self.run_defers(&mine, st);
        // What the deferred expressions move is moved now, as the block ends.
        if !st.dead {
            self.deferred_moves(&mine, st);
        }
    }

    /// The block exits: its deferred expressions use their views now.
    fn run_defers(&mut self, list: &[(Vec<LocalId>, Span, ir::Expr)], st: &State) {
        let was = std::mem::replace(&mut self.exiting, true);
        for (ids, at, _) in list.iter().rev() {
            for id in ids {
                self.use_view(*id, *at, st);
            }
        }
        self.exiting = was;
    }

    /// The deferred expressions run as their block ends: they may not use what was moved since
    /// they were written, and what they move is moved from then on. Each problem is reported
    /// once, however many ways out of the block there are.
    fn deferred_moves(&mut self, list: &[(Vec<LocalId>, Span, ir::Expr)], st: &mut State) {
        let (was_defer, was_exiting) = (std::mem::replace(&mut self.in_defer, true), std::mem::replace(&mut self.exiting, true));
        let before = self.diags.len();
        for (_, _, e) in list.iter().rev() {
            self.expr(e, st);
        }
        let mut fresh = self.diags.split_off(before);
        fresh.retain(|d| !self.diags.iter().any(|o| o.code == d.code && o.span == d.span));
        self.diags.extend(fresh);
        self.in_defer = was_defer;
        self.exiting = was_exiting;
    }

    /// Leaving the blocks from `from` outwards, by `return`, `?`, `break` or `continue`.
    fn exit_blocks(&mut self, from: usize, st: &State) {
        let open: Vec<_> = self.defers[from.min(self.defers.len())..].iter().rev().cloned().collect();
        let mut after = st.clone();
        for list in open {
            self.run_defers(&list, &after);
            if !after.dead {
                self.deferred_moves(&list, &mut after);
            }
        }
    }

    fn line(&self, s: Span) -> usize {
        self.src.line_col(s.lo).0
    }

    fn use_local(&mut self, id: LocalId, path: &[u32], span: Span, st: &mut State) {
        if st.dead {
            return;
        }
        self.use_view(id, span, st);
        self.owner_used(id, path, span, st);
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
        // A move inside a loop meets itself on the next pass.
        let mut d = if m.at == span {
            Diagnostic::new("E0301", format!("`{}` was moved and can no longer be used", name), span, format!("{}, on an earlier pass of the loop", note))
        } else {
            Diagnostic::new("E0301", format!("`{}` was moved and can no longer be used", name), span, "used here after the move").related(m.at, note)
        };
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
        self.changed(inner, inner.span, true, st);
    }

    // ---------- views ----------

    /// A mutable view: a `mut` local, a `for mut` element or a `mut` pattern binding. While
    /// it is in use, what it points into is reached only through it.
    fn exclusive(&self, id: LocalId) -> bool {
        let l = &self.f.locals[id];
        l.by_ref && l.mutable && matches!(l.kind, LocalKind::View | LocalKind::Owning)
    }

    /// `id` at `path` is used directly: the mutable views into it end.
    fn owner_used(&mut self, id: LocalId, path: &[u32], span: Span, st: &mut State) {
        if st.dead || self.in_defer || self.exclusives.is_empty() {
            return;
        }
        for k in 0..self.exclusives.len() {
            let v = self.exclusives[k];
            if v == id || st.stale[v].is_some() || st.borrows[v].is_empty() {
                continue;
            }
            let hit = st.borrows[v].iter().chain(st.via[v].iter()).any(|b| b.root == id && overlaps(&b.path, path));
            if hit {
                st.stale[v] = Some(Stale { at: span, owner: id, moved: false, why: Why::Use(self.binding) });
            }
        }
    }

    /// The task may wait here: mutable views into `shared mut` objects end, since other
    /// tasks may change the objects meanwhile.
    fn awaited(&mut self, at: Span, st: &mut State) {
        if st.dead {
            return;
        }
        for k in 0..self.exclusives.len() {
            let v = self.exclusives[k];
            if self.into_shared[v] && st.stale[v].is_none() && !st.borrows[v].is_empty() {
                let owner = st.borrows[v][0].root;
                st.stale[v] = Some(Stale { at, owner, moved: false, why: Why::Await });
            }
        }
    }

    /// Whether a place is inside a `shared mut` object.
    fn reaches_shared(&self, e: &ir::Expr) -> bool {
        match &e.kind {
            K::Coerce(Coerce::SharedDeref, b) => matches!(b.ty, Ty::Shared(_, true)) || self.reaches_shared(b),
            K::Local(id) => self.into_shared[*id],
            K::Builtin(Builtin::MapSlot | Builtin::MapGet | Builtin::ListFirst | Builtin::ListLast, args) => self.reaches_shared(&args[0].expr),
            K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(_, b) | K::Unwrap(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) => self.reaches_shared(b),
            _ => false,
        }
    }

    /// Whether a value of this type holds a pointer to data, its own or someone else's.
    fn holds_pointer(&self, t: &Ty, seen: &mut Vec<usize>) -> bool {
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Void | Ty::Never | Ty::Range(_) | Ty::Ptr(_) | Ty::CFn(..) | Ty::Arena | Ty::CNamed(_) | Ty::Poison => false,
            Ty::Array(e, _) | Ty::Option(e) => self.holds_pointer(e, seen),
            Ty::Result(a, b) => self.holds_pointer(a, seen) || self.holds_pointer(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.holds_pointer(t, seen)),
            Ty::Struct(id) => {
                if seen.contains(id) {
                    return false;
                }
                seen.push(*id);
                self.p.structs[*id].fields.iter().any(|f| self.holds_pointer(&f.ty, seen))
            }
            Ty::Enum(id) => {
                if seen.contains(&(usize::MAX - id)) {
                    return false;
                }
                seen.push(usize::MAX - id);
                self.p.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| self.holds_pointer(&f.ty, seen)))
            }
            _ => true,
        }
    }

    /// Collects what the value of `e` points into. A plain value is copied and points at
    /// nothing, unless `force` says the place itself is what is held.
    fn refs(&self, e: &ir::Expr, st: &State, force: bool, out: &mut Refs) {
        if !force && !self.holds_pointer(&e.ty, &mut vec![]) {
            return;
        }
        if let Some(p) = place_of(e) {
            if self.f.locals[p.root].kind == LocalKind::View {
                out.borrows.extend(st.borrows[p.root].iter().cloned());
                out.via.push(p.clone());
                // A part of the view is a part of what the views it came from point into.
                out.via.extend(st.via[p.root].iter().map(|b| {
                    let mut b = b.clone();
                    if !b.deep {
                        b.path.extend_from_slice(&p.path);
                        b.deep = p.deep;
                    }
                    b
                }));
            } else {
                // An owner of views, such as a `List<str>`, also points where they point.
                out.borrows.extend(st.borrows[p.root].iter().cloned());
                out.borrows.push(p.clone());
                out.via.extend(st.via[p.root].iter().cloned());
            }
            return;
        }
        let args_of = |args: &[ir::Arg], out: &mut Refs| {
            for a in args {
                if a.mode != ParamMode::Own {
                    self.refs(&a.expr, st, false, out);
                }
            }
        };
        match &e.kind {
            // A moved value takes along what it pointed into, and nothing else.
            K::Move(b) => match place_of(b) {
                Some(p) => {
                    out.borrows.extend(st.borrows[p.root].iter().cloned());
                    out.via.extend(st.via[p.root].iter().cloned());
                }
                None => self.refs(b, st, false, out),
            },
            K::Coerce(_, b) | K::Try(b, _) | K::Unwrap(b) | K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) => {
                self.refs(b, st, false, out)
            }
            K::Coalesce(a, b, _) | K::If(_, a, b) => {
                self.refs(a, st, false, out);
                self.refs(b, st, false, out);
            }
            K::Match(m) => {
                for arm in &m.arms {
                    if let ir::ArmBody::Expr(x) = &arm.body {
                        self.refs(x, st, false, out);
                    }
                }
            }
            K::Block(_, Some(tail)) => self.refs(tail, st, false, out),
            K::Call(f, _, args, _) => {
                if is_view_type(&e.ty) || self.p.fns[*f].ret_ref {
                    args_of(args, out);
                }
            }
            K::IfaceCall(_, args, _) | K::DynCall(_, _, args, _) | K::CCall(_, args) => {
                if is_view_type(&e.ty) {
                    args_of(args, out);
                }
            }
            K::CallValue(f, args) => {
                if is_view_type(&e.ty) {
                    let modes = match &f.ty {
                        Ty::Fn(_, _, m) => *m,
                        _ => crate::types::Modes::READ,
                    };
                    for (i, a) in args.iter().enumerate() {
                        if modes.get(i) != ParamMode::Own {
                            self.refs(a, st, false, out);
                        }
                    }
                }
            }
            K::Builtin(b, args) => {
                if matches!(b, Builtin::MapGet | Builtin::MapSlot | Builtin::StrTrim | Builtin::ListFirst | Builtin::ListLast) {
                    self.refs(&args[0].expr, st, false, out);
                } else if is_view_type(&e.ty) {
                    args_of(args, out);
                }
            }
            K::Iter(l) => {
                self.refs(&l.seq, st, true, out);
                for stage in &l.stages {
                    if let (ir::StageKind::Map, Some(b)) = (stage.kind, &stage.body) {
                        self.refs(b, st, false, out);
                    }
                }
            }
            K::Tuple(items) | K::Array(items) | K::ListLit(items) | K::StructLit(_, items, _) | K::Variant(_, _, items, _) => {
                for i in items {
                    self.refs(i, st, false, out);
                }
            }
            // A borrowed closure points at every variable it uses.
            K::Closure(c) if !c.owned => {
                for x in &c.captures {
                    self.refs(x, st, true, out);
                }
            }
            _ => {}
        }
    }

    fn refs_of(&self, from: &[&ir::Expr], st: &State, force: bool) -> Refs {
        let mut r = Refs::default();
        for e in from {
            self.refs(e, st, force, &mut r);
        }
        let mut out = Refs::default();
        for b in r.borrows {
            if !out.borrows.contains(&b) {
                out.borrows.push(b);
            }
        }
        for v in r.via {
            if !out.via.contains(&v) {
                out.via.push(v);
            }
        }
        out
    }

    /// A local gets its value from `from`: a view starts pointing where that points.
    fn bind(&mut self, local: LocalId, from: &[&ir::Expr], st: &mut State) {
        self.bind_part(local, from, &[], false, st)
    }

    /// As `bind`, for a local that gets one part of the value: the part at `path`, or an
    /// element of it (`element`).
    fn bind_part(&mut self, local: LocalId, from: &[&ir::Expr], path: &[u32], element: bool, st: &mut State) {
        if st.dead {
            return;
        }
        // Set only where they change, so that the state stays shared with others (`Locals`).
        st.stale.set(local, None);
        st.moved.set(local, vec![]);
        let l = &self.f.locals[local];
        let points = l.by_ref || ((l.kind == LocalKind::View || is_view_type(&l.ty)) && self.holds_pointer(&l.ty, &mut vec![]));
        let mut r = if points { self.refs_of(from, st, true) } else { Refs::default() };
        for b in r.borrows.iter_mut().chain(r.via.iter_mut()) {
            if !b.deep {
                b.path.extend_from_slice(path);
                b.deep = element;
            }
        }
        st.borrows.set(local, r.borrows);
        st.via.set(local, r.via);
        if self.exclusive(local) {
            self.into_shared[local] = from.iter().any(|e| self.reaches_shared(e));
        }
    }

    fn name(&self, id: LocalId) -> String {
        self.f.locals[id].name.clone()
    }

    /// A view is read, or written through: its owner must not have changed since it was made.
    fn use_view(&mut self, id: LocalId, span: Span, st: &State) {
        if st.dead || self.reported_stale[id] {
            return;
        }
        let Some(s) = &st.stale[id] else { return };
        self.reported_stale[id] = true;
        if self.exclusive(id) {
            let s = s.clone();
            // The other view of the pair is not reported again.
            if let Why::Use(Some(other)) = s.why {
                self.reported_stale[other] = true;
            }
            self.mutable_view_ended(id, &s, span);
            return;
        }
        let (view, owner) = (self.name(id), self.name(s.owner));
        let (what, note) = if s.moved { ("moved", format!("`{}` is moved here", owner)) } else { ("changed", format!("`{}` is changed here", owner)) };
        let l = &self.f.locals[id];
        let label = if self.exiting { format!("deferred to the end of the block, where `{}` points into `{}` as it was before", view, owner) } else { format!("`{}` points into `{}` as it was before", view, owner) };
        let mut d = Diagnostic::new("E0308", format!("`{}` is used after `{}` was {}", view, owner, what), span, label)
            .related(s.at, note)
            .related(l.decl, format!("`{}` is a view of `{}`, not a copy", view, owner));
        if let Some(init) = self.init[id] {
            if (l.kind == LocalKind::View || matches!(l.ty, Ty::Str | Ty::Slice(_))) && !uncopyable(self.p, &l.ty, &mut vec![]) {
                let text = self.src.slice(init).to_string();
                d = d.suggestion(
                    format!("keep a copy: change `{}` to `{}.copy()` on line {}", text, text, self.line(init)),
                    vec![edit(Span::empty_at(init.hi), ".copy()")],
                );
            }
        }
        self.diags.push(d);
    }

    /// A mutable view is used after its owner was used directly (E0212), or after an
    /// `await` while it points into a `shared mut` object (E0214).
    fn mutable_view_ended(&mut self, id: LocalId, s: &Stale, span: Span) {
        let (view, owner) = (self.name(id), self.name(s.owner));
        let decl = self.f.locals[id].decl;
        if s.why == Why::Await {
            self.diags.push(
                Diagnostic::new("E0214", format!("`{}` is used after an `await` while it points into a `shared mut` object", view), span, "other tasks may have changed or freed the place while this one waited")
                    .related(s.at, "the task waits here")
                    .related(decl, format!("`{}` is a mutable view into `{}`; name the place again after the `await`", view, owner)),
            );
            return;
        }
        let what = match (s.why, s.moved) {
            (Why::Change, true) => "moved",
            (Why::Change, false) => "changed",
            _ => "used",
        };
        let message = match s.why {
            Why::Use(Some(other)) => format!("`{}` and `{}` are mutable views of `{}` in use at the same time", view, self.name(other), owner),
            _ => format!("`{}` is {} while `{}`, a mutable view of it, is still in use", owner, what, view),
        };
        let label = match s.why {
            Why::Use(Some(other)) => format!("`{}` is made from `{}` here", self.name(other), owner),
            _ => format!("{} here", what),
        };
        self.diags.push(
            Diagnostic::new("E0212", message, s.at, label)
                .related(span, if self.exiting { format!("`{}` is still used here, when the block ends", view) } else { format!("`{}` is still used here", view) })
                .related(decl, format!("`{}` is a mutable view of `{}`: until its last use, reach `{}` only through it", view, owner, owner)),
        );
    }

    /// The value at `place` is changed (or moved away): views into it can no longer be used,
    /// and a `for` loop going through it cannot go on.
    fn changed(&mut self, place: &ir::Expr, at: Span, moved: bool, st: &mut State) {
        if st.dead || self.in_defer {
            return;
        }
        let Some(p) = place_of(place) else { return };
        if let Some(caps) = &self.f.closure {
            if let Some(k) = caps.iter().position(|(id, by_ref)| *id == p.root && *by_ref) {
                if !self.changed_captures.contains(&k) {
                    self.changed_captures.push(k);
                }
            }
        }
        // A change made through a view (a `for mut` element, a `mut` binding) changes what
        // the view points into; the view and the views it came from stay usable.
        let through = self.f.locals[p.root].kind == LocalKind::View;
        let (targets, mut skip) = if through { (st.borrows[p.root].clone(), st.via[p.root].iter().map(|b| b.root).collect()) } else { (vec![p.clone()], vec![]) };
        skip.push(p.root);
        let earlier = self.arg_views.iter().flatten().find(|(bs, _, _)| targets.iter().any(|t| bs.iter().any(|b| b.root == t.root && overlaps(&b.path, &t.path)))).map(|(_, sp, part)| (*sp, *part));
        if let Some((arg, part)) = earlier {
            let name = self.name(targets.iter().map(|t| t.root).next().unwrap_or(p.root));
            let what = if moved { "moved" } else { "changed" };
            let d = if part {
                Diagnostic::new("E0208", format!("`{}` is {} while an earlier part of the expression points into it", name, what), at, format!("{} here", what))
                    .related(arg, format!("this was worked out first and points into `{}`; pass a copy with `.copy()`", name))
            } else {
                Diagnostic::new("E0208", format!("`{}` is {} while an earlier argument of the call points into it", name, what), at, format!("{} here, before the call starts", what))
                    .related(arg, format!("this argument was worked out first and points into `{}`; pass a copy with `.copy()`", name))
            };
            self.diags.push(d);
        }
        for k in 0..self.pointers.len() {
            let v = self.pointers[k];
            // A mutable view ended by the use of its owner in this very change is ended by the change.
            // Looked at before it is changed, so that chunks shared with other states stay shared.
            let ends = matches!(&st.stale[v], Some(s @ Stale { why: Why::Use(None), .. }) if at.lo <= s.at.lo && s.at.hi <= at.hi && s.at.lo == place.span.lo);
            if ends {
                if let Some(s) = &mut st.stale[v] {
                    s.at = at;
                    s.moved = moved;
                    s.why = Why::Change;
                }
            }
            if st.stale[v].is_some() || st.borrows[v].is_empty() || (through && skip.contains(&v)) {
                continue;
            }
            // A view made from another part of the view changed through is not in the change.
            if through && st.via[v].iter().any(|b| b.root == p.root) && st.via[v].iter().all(|b| b.root != p.root || !overlaps(&b.path, &p.path)) {
                continue;
            }
            let hit = targets.iter().find(|t| st.borrows[v].iter().any(|b| b.root == t.root && overlaps(&b.path, &t.path)));
            if let Some(t) = hit {
                st.stale[v] = Some(Stale { at, owner: t.root, moved, why: Why::Change });
            }
        }
        if through {
            return;
        }
        for (i, (seq, _)) in self.seqs.iter().enumerate() {
            // Changing one element in place leaves the sequence itself as it was.
            let hit = seq.iter().any(|s| s.root == p.root && overlaps(&s.path, &p.path) && !(!s.deep && p.deep && s.path == p.path));
            if hit {
                if let Some(slot @ None) = st.loops.get_mut(i) {
                    *slot = Some(Stale { at, owner: p.root, moved, why: Why::Change });
                }
            }
        }
    }

    /// Works out a call's arguments in order. A view given as one argument must still be
    /// good when the call starts, so a later argument may not change what it points into.
    fn arguments(&mut self, args: &[&ir::Arg], fname: Option<String>, st: &mut State) {
        self.arg_views.push(vec![]);
        for a in args {
            let into = if a.mode == ParamMode::Own { fname.clone() } else { None };
            self.consumed(&a.expr, st, None, into);
            if a.mode == ParamMode::Read && !st.dead {
                let r = self.refs_of(&[&a.expr], st, false);
                if !r.borrows.is_empty() {
                    self.arg_views.last_mut().unwrap().push((r.borrows, a.expr.span, false));
                }
            }
        }
        self.arg_views.pop();
    }

    /// Works out the operands of an operator, or the parts of a tuple or list, in order, as
    /// arguments are: a later one may not change what an earlier one points into.
    fn in_order(&mut self, parts: &[&ir::Expr], st: &mut State) {
        self.arg_views.push(vec![]);
        for e in parts {
            self.consumed(e, st, None, None);
            if !st.dead {
                let r = self.refs_of(&[e], st, false);
                if !r.borrows.is_empty() {
                    self.arg_views.last_mut().unwrap().push((r.borrows, e.span, true));
                }
            }
        }
        self.arg_views.pop();
    }

    /// The arguments of a call have been evaluated: those passed as `mut` are changed by it,
    /// and no other argument may point into them.
    fn call_changes(&mut self, builtin: Option<Builtin>, args: &[ir::Arg], span: Span, st: &mut State) {
        if !st.dead && !self.quiet {
            self.closure_changes(args, st);
        }
        if st.dead || !args.iter().any(|a| a.mode == ParamMode::Mut) {
            return;
        }
        for (i, a) in args.iter().enumerate() {
            if a.mode != ParamMode::Mut {
                continue;
            }
            let Some(p) = place_of(&a.expr) else { continue };
            let targets = if self.f.locals[p.root].kind == LocalKind::View { st.borrows[p.root].clone() } else { vec![p.clone()] };
            for (j, b) in args.iter().enumerate() {
                if i == j {
                    continue;
                }
                let mut r = self.refs_of(&[&b.expr], st, false);
                // `text.push("{a}{b}")` writes each piece straight into `text` (unless a piece
                // names `text`, when the string is made first), so no piece may point into it.
                let inner = match &b.expr.kind {
                    K::Coerce(Coerce::StrView, x) => &**x,
                    _ => &b.expr,
                };
                if let (Some(Builtin::StringPush), K::Interp(parts)) = (builtin, &inner.kind) {
                    let mut names_target = false;
                    ir::walk_expr(inner, &mut |e| names_target |= matches!(e.kind, K::Local(id) if id == p.root));
                    if !names_target {
                        let pieces: Vec<&ir::Expr> = parts.iter().filter_map(|part| if let ir::IPart::Expr(x, _) = part { Some(x) } else { None }).collect();
                        r = self.refs_of(&pieces, st, false);
                    }
                }
                let hit = targets.iter().find(|t| r.borrows.iter().any(|x| x.root == t.root && overlaps(&x.path, &t.path)));
                if let Some(t) = hit {
                    let name = self.name(t.root);
                    let (message, note) = if matches!(b.expr.kind, K::Closure(_)) {
                        (format!("`{}` is changed by this call while a closure passed to it uses `{}`", name, name), format!("this closure uses `{}`, which is being changed while it runs", name))
                    } else {
                        (
                            format!("`{}` is changed by this call while another argument points into it", name),
                            format!("this points into `{}`; pass a copy with `.copy()`, or work it out before the call", name),
                        )
                    };
                    self.diags.push(Diagnostic::new("E0208", message, a.expr.span, "changed by the call").related(b.expr.span, note));
                    break;
                }
            }
        }
        for a in args {
            if a.mode == ParamMode::Mut {
                self.changed(&a.expr, span, false, st);
            }
        }
    }

    /// A closure passed to a call may change what another argument points into while the
    /// call uses that argument, as in `apply(() => items[0].push(1), items)` (E0208).
    fn closure_changes(&mut self, args: &[ir::Arg], st: &State) {
        for (i, a) in args.iter().enumerate() {
            let K::Closure(c) = &a.expr.kind else { continue };
            if c.owned {
                continue;
            }
            let Some(changes) = self.shared.changes.get(&c.fid).cloned() else { continue };
            let mut targets = vec![];
            for k in changes {
                let Some(p) = c.captures.get(k).and_then(place_of) else { continue };
                if self.f.locals[p.root].kind == LocalKind::View {
                    targets.extend(st.borrows[p.root].iter().cloned());
                } else {
                    targets.push(p);
                }
            }
            for (j, b) in args.iter().enumerate() {
                // A `mut` argument is checked against the closures that use it already.
                if i == j || b.mode != ParamMode::Read {
                    continue;
                }
                // Another closure reads the variables it uses where they are, and only the
                // views among them can be left behind.
                let r = match &b.expr.kind {
                    K::Closure(c2) if !c2.owned => {
                        let views: Vec<&ir::Expr> = c2.captures.iter().filter(|x| place_of(x).map(|p| self.f.locals[p.root].kind == LocalKind::View || is_view_type(&self.f.locals[p.root].ty)).unwrap_or(false)).collect();
                        self.refs_of(&views, st, true)
                    }
                    _ => self.refs_of(&[&b.expr], st, false),
                };
                let hit = targets.iter().find(|t| r.borrows.iter().any(|x| x.root == t.root && overlaps(&x.path, &t.path)));
                // An earlier argument is reported where the closure is made, as the change is
                // noted there.
                let reported = self.diags.iter().any(|d| d.code == "E0208" && d.span == a.expr.span);
                if let Some(t) = hit.filter(|_| !reported) {
                    let name = self.name(t.root);
                    self.diags.push(
                        Diagnostic::new("E0208", format!("a closure passed to this call changes `{}` while another argument points into it", name), a.expr.span, format!("this closure changes `{}`", name))
                            .related(b.expr.span, format!("this points into `{}`, which may change while the call uses it; pass a copy with `.copy()`", name)),
                    );
                    break;
                }
            }
        }
    }

    /// A `for` loop reached the end of a pass and goes on: its sequence must be as it was.
    fn loop_goes_on(&mut self, ch: &Stale, seq: Span) {
        let owner = self.name(ch.owner);
        let what = if ch.moved { "moved" } else { "changed" };
        self.diags.push(
            Diagnostic::new("E0309", format!("`{}` is {} while a loop is going through it", owner, what), ch.at, format!("{} here, and the loop goes on afterwards", what))
                .related(seq, "the loop goes through it here; make the change after the loop, or loop over a copy"),
        );
    }

    fn consumed(&mut self, e: &ir::Expr, st: &mut State, into: Option<LocalId>, into_fn: Option<String>) {
        if let K::Move(inner) = &e.kind {
            self.expr(inner, st);
            self.do_move(inner, st, into, into_fn);
        } else {
            self.expr(e, st);
        }
    }

    /// A loop: its body is checked until the state at its start stops changing, so that what
    /// one pass does is seen by the next. `seq` is what a `for` loop goes through.
    fn looped(&mut self, st: &mut State, seq: Option<(Vec<Borrow>, Span)>, mut body: impl FnMut(&mut Self, &mut State)) {
        let before = st.clone();
        let mut head = st.clone();
        let mut exits: Option<State> = None;
        let has_seq = seq.is_some();
        let seq_span = seq.as_ref().map(|s| s.1);
        if let Some(s) = seq {
            self.seqs.push(s);
        }
        self.loop_defers.push(self.defers.len());
        for _ in 0..4 {
            let mut s = head.clone();
            if has_seq {
                s.loops.push(None);
            }
            self.jumps.push(Jumps::default());
            body(self, &mut s);
            let j = self.jumps.pop().unwrap();
            // The next pass starts from the end of the body and from every `continue`.
            let mut back = match &j.continues {
                Some(c) => merge(&s, c),
                None => s,
            };
            if has_seq {
                if let (false, Some(Some(ch))) = (back.dead, back.loops.last().cloned()) {
                    self.loop_goes_on(&ch, seq_span.unwrap());
                }
                back.loops.pop();
            }
            if let Some(mut b) = j.breaks {
                if has_seq {
                    b.loops.pop();
                }
                merge_into(&mut exits, &b);
            }
            let next = merge(&before, &back);
            let stable = next == head;
            head = next;
            if stable {
                break;
            }
        }
        if has_seq {
            self.seqs.pop();
        }
        self.loop_defers.pop();
        *st = match &exits {
            Some(x) => merge(&head, x),
            None => head,
        };
        st.dead = before.dead;
    }

    /// What a `for` loop or an iterator chain goes through.
    fn seq_of(&self, seq: &ir::Expr, st: &State) -> Option<(Vec<Borrow>, Span)> {
        Some((self.refs_of(&[seq], st, true).borrows, seq.span))
    }

    /// After `place = value`.
    fn assigned(&mut self, place: &ir::Expr, value: &ir::Expr, span: Span, st: &mut State) {
        if let K::Local(id) = place.kind {
            let l = &self.f.locals[id];
            // A view variable is pointed somewhere else; nothing is written through it.
            if !(l.by_ref && l.mutable) && (l.kind == LocalKind::View || is_view_type(&l.ty)) {
                // A `str` or slice variable is itself a view: pointing it elsewhere, as in
                // `rest = rest[1..rest.len]`, changes no data, so views taken from it stay good.
                if l.kind != LocalKind::View && !matches!(l.ty, Ty::Str | Ty::Slice(_)) {
                    self.changed(place, span, false, st);
                }
                let moved = st.moved[id].clone();
                self.bind(id, &[value], st);
                st.moved[id] = moved;
                return;
            }
        }
        if let Some(p) = place_of(place) {
            if self.f.locals[p.root].kind == LocalKind::View || self.exclusive(p.root) {
                self.use_view(p.root, place.span, st);
            }
        }
        match &place.kind {
            // `map[key] = value` may add an entry, which changes the map itself.
            K::Index(b, _) if matches!(b.ty, Ty::Map(..)) => self.changed(b, span, false, st),
            _ => self.changed(place, span, false, st),
        }
    }

    fn stmt(&mut self, s: &ir::Stmt, st: &mut State) {
        match s {
            ir::Stmt::Let { local, init } => {
                let me = if self.exclusive(*local) { Some(*local) } else { None };
                let was = std::mem::replace(&mut self.binding, me);
                self.consumed(init, st, Some(*local), None);
                self.binding = was;
                self.bind(*local, &[init], st);
                if matches!(init.kind, K::Local(_) | K::Field(..) | K::TupleField(..) | K::Index(..) | K::SliceRange(..) | K::Unwrap(_)) {
                    self.init[*local] = Some(init.span);
                }
            }
            ir::Stmt::LetTuple { locals, init, .. } => {
                self.consumed(init, st, None, None);
                for (k, l) in locals.iter().enumerate() {
                    if let Some(l) = l {
                        self.bind_part(*l, &[init], &[0x1_0000 | k as u32], false, st);
                    }
                }
            }
            ir::Stmt::Discard(e) | ir::Stmt::Expr(e) => self.consumed(e, st, None, None),
            ir::Stmt::Assign { place, op, value, span } => {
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
                let _ = span;
                self.assigned(place, value, Span { lo: place.span.lo, hi: value.span.hi.max(place.span.hi) }, st);
            }
            ir::Stmt::If { cond, then, els } => {
                let mut binding = None;
                match cond {
                    ir::Cond::Bool(c) => self.expr(c, st),
                    ir::Cond::Some { local, opt } => {
                        self.expr(opt, st);
                        binding = local.map(|l| (l, opt));
                    }
                }
                let mut a = st.clone();
                if let Some((l, opt)) = binding {
                    self.bind_part(l, &[opt], &[0xF_0001], false, &mut a);
                }
                self.block(then, &mut a);
                let mut b = st.clone();
                if let Some(e) = els {
                    self.block(e, &mut b);
                }
                *st = merge(&a, &b);
            }
            ir::Stmt::While { cond, body } => self.looped(st, None, |mc, s| {
                mc.expr(cond, s);
                mc.block(body, s);
            }),
            ir::Stmt::ForRange { lo, hi, step, body, .. } => {
                self.expr(lo, st);
                self.expr(hi, st);
                if let Some(s) = step {
                    self.expr(s, st);
                }
                self.looped(st, None, |mc, s| mc.block(body, s));
            }
            ir::Stmt::ForEach { seq, body, elem, .. } => {
                self.expr(seq, st);
                let going = self.seq_of(seq, st);
                self.looped(st, going, |mc, s| {
                    if let Some(e) = elem {
                        mc.bind_part(*e, &[seq], &[], true, s);
                    }
                    mc.block(body, s)
                });
            }
            ir::Stmt::ForSource { source, seq, body, first, second } => {
                if let ir::IterSource::Split(sep) = source {
                    self.expr(sep, st);
                }
                self.expr(seq, st);
                let going = self.seq_of(seq, st);
                self.looped(st, going, |mc, s| {
                    for l in [first, second].into_iter().flatten() {
                        mc.bind_part(*l, &[seq], &[], true, s);
                    }
                    mc.block(body, s)
                });
            }
            ir::Stmt::Block(b) => self.block(b, st),
            // Checked where it is written: it may only use what is still there then. What it
            // changes is changed when the block ends, after every view made in it.
            // What it moves is moved when the block ends, so it is checked here on a copy of
            // the state.
            ir::Stmt::Defer(e) => {
                let was = std::mem::replace(&mut self.in_defer, true);
                self.expr(e, &mut st.clone());
                self.in_defer = was;
                let mut views = vec![];
                ir::walk_expr(e, &mut |x| {
                    if let K::Local(id) = x.kind {
                        if !views.contains(&id) {
                            views.push(id);
                        }
                    }
                });
                views.retain(|id| {
                    let l = &self.f.locals[*id];
                    l.kind == LocalKind::View || is_view_type(&l.ty) || (l.by_ref && l.mutable && matches!(l.kind, LocalKind::Owning))
                });
                if let Some(top) = self.defers.last_mut() {
                    top.push((views, e.span, e.clone()));
                }
            }
            ir::Stmt::Match(m) => self.match_(m, st),
            ir::Stmt::Return(e) => {
                if let Some(e) = e {
                    self.consumed(e, st, None, None);
                }
                self.exit_blocks(0, st);
                st.dead = true;
            }
            ir::Stmt::Await { dest, task, .. } => {
                self.consumed(task, st, None, None);
                self.awaited(task.span, st);
                if let Some(d) = dest {
                    self.bind(*d, &[], st);
                }
            }
            ir::Stmt::Break | ir::Stmt::Continue => {
                let from = self.loop_defers.last().copied().unwrap_or(0);
                self.exit_blocks(from, st);
                if let (false, Some(j)) = (st.dead, self.jumps.last_mut()) {
                    merge_into(if matches!(s, ir::Stmt::Break) { &mut j.breaks } else { &mut j.continues }, st);
                }
                st.dead = true;
            }
            ir::Stmt::Assert(e, _) => self.expr(e, st),
        }
    }

    /// A closure that uses the function's variables in place. What it changes counts as
    /// changed here, and it is checked later knowing which of its captures share data.
    fn borrowed_closure(&mut self, c: &ir::ClosureLit, span: Span, st: &mut State) {
        if !self.shared.changes.contains_key(&c.fid) {
            let found = analyze(self.p, self.src, c.fid, self.shared, true).1;
            self.shared.changes.insert(c.fid, found);
        }
        for k in self.shared.changes[&c.fid].clone() {
            if let Some(x) = c.captures.get(k) {
                self.changed(x, span, false, st);
            }
        }
        if self.quiet || st.dead {
            return;
        }
        let Some(caps) = &self.p.fns[c.fid].closure else { return };
        for (i, x) in c.captures.iter().enumerate() {
            let K::Local(v) = x.kind else { continue };
            if st.borrows[v].is_empty() {
                continue;
            }
            for (j, y) in c.captures.iter().enumerate() {
                let Some(owner) = place_of(y) else { continue };
                if i != j && st.borrows[v].iter().any(|b| b.root == owner.root) {
                    let pair = (caps[i].0, caps[j].0);
                    let known = self.shared.aliases.entry(c.fid).or_default();
                    if !known.contains(&pair) {
                        known.push(pair);
                    }
                }
            }
        }
        if self.shared.queued.insert(c.fid) {
            self.shared.queue.push(c.fid);
        }
    }

    fn match_(&mut self, m: &ir::Match, st: &mut State) {
        self.expr(&m.scrut, st);
        let mut out: Option<State> = None;
        // What the guards before an arm did, which the arm sees.
        let mut before = st.clone();
        for arm in &m.arms {
            let mut s = before.clone();
            let mut binds = vec![];
            arm.pats.iter().for_each(|p| pat_binds(p, &mut vec![], &mut binds));
            for (b, path) in binds {
                self.bind_part(b, &[&m.scrut], &path, false, &mut s);
            }
            if let Some(g) = &arm.guard {
                self.expr(g, &mut s);
                before = merge(&before, &s);
            }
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
            | K::Unwrap(b)
            | K::ErrorNew(b)
            | K::WeakNew(b)
            | K::AddrOf(b)
            | K::Deref(b)
            | K::HandleCopy(b, _) => {
                self.expr(b, st)
            }
            // An error passed on leaves every block, running their deferred expressions.
            K::Try(b, _) => {
                self.expr(b, st);
                self.exit_blocks(0, st);
            }
            K::Binary(BinOp::And | BinOp::Or, a, b) | K::Range(a, b) => {
                self.expr(a, st);
                self.expr(b, st);
            }
            K::Index(a, b) | K::Binary(_, a, b) => self.in_order(&[a, b], st),
            K::SliceRange(a, b, c, _) => self.in_order(&[a, b, c], st),
            K::SharedNew(b) => self.consumed(b, st, None, None),
            K::Await(b) => {
                self.consumed(b, st, None, None);
                self.awaited(e.span, st);
            }
            K::Closure(c) => {
                for x in &c.captures {
                    self.consumed(x, st, None, Some(CLOSURE.to_string()));
                }
                if !c.owned {
                    self.borrowed_closure(c, e.span, st);
                }
            }
            K::CallValue(f, args) => {
                self.expr(f, st);
                // A function value is given its arguments as its type says, as a function is.
                let modes = match &f.ty {
                    Ty::Fn(_, _, m) => *m,
                    _ => crate::types::Modes::READ,
                };
                let args: Vec<ir::Arg> = args.iter().enumerate().map(|(i, a)| ir::Arg { expr: a.clone(), mode: modes.get(i) }).collect();
                self.arguments(&ir::in_order(&args, &[]), None, st);
                self.call_changes(None, &args, e.span, st);
            }
            K::Iter(l) => {
                if let ir::IterSource::Split(sep) = &l.source {
                    self.expr(sep, st);
                }
                self.expr(&l.seq, st);
                let going = self.seq_of(&l.seq, st);
                // The steps run once per element.
                self.looped(st, going, |mc, s| {
                    let mut from: Vec<&ir::Expr> = vec![&l.seq];
                    for stage in &l.stages {
                        if let Some(p) = stage.param {
                            mc.bind_part(p, &from, &[], true, s);
                        }
                        if let Some(b) = &stage.body {
                            mc.consumed(b, s, None, None);
                            if stage.kind == ir::StageKind::Map {
                                from.push(b);
                            }
                        }
                    }
                    if let Some(p) = l.param {
                        mc.bind_part(p, &from, &[], true, s);
                    }
                    if let Some(b) = &l.body {
                        mc.expr(b, s);
                    }
                });
            }
            K::IfaceCall(_, args, order) | K::DynCall(_, _, args, order) => {
                self.arguments(&ir::in_order(args, order), None, st);
                self.call_changes(None, args, e.span, st);
            }
            K::CCall(_, args) => {
                self.arguments(&ir::in_order(args, &[]), None, st);
                self.call_changes(None, args, e.span, st);
            }
            K::Call(fid, _, args, order) => {
                let fname = self.p.fns[*fid].name.clone();
                self.arguments(&ir::in_order(args, order), Some(fname), st);
                self.call_changes(None, args, e.span, st);
            }
            K::Builtin(b, args) => {
                self.arguments(&ir::in_order(args, &[]), None, st);
                self.call_changes(Some(*b), args, e.span, st);
            }
            K::Coalesce(a, b, _) => {
                self.consumed(a, st, None, None);
                // The fallback runs only when there is no value.
                let mut s2 = st.clone();
                self.consumed(b, &mut s2, None, None);
                *st = merge(st, &s2);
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
            K::StructLit(_, items, order) | K::Variant(_, _, items, order) => {
                self.in_order(&ir::in_order(items, order), st);
            }
            K::Tuple(items) | K::Array(items) | K::ListLit(items) => {
                let parts: Vec<&ir::Expr> = items.iter().collect();
                self.in_order(&parts, st);
            }
            _ => {}
        }
    }
}
