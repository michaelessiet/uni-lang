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
    /// The owner was freed: a local at the end of its scope, a temporary value at the end of
    /// its statement (or block, for a `const` or `var`).
    Freed(Life),
}

/// Where an owner's life ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Life {
    /// The end of the block it is declared in.
    Block,
    /// The end of the statement it is made in.
    Statement,
    /// The end of the step of an iterator chain it is made in.
    Element,
}

/// Borrows of temporary values (a call's result, a literal) have roots from here on: the
/// temporary's number is added to it.
const TEMP0: usize = usize::MAX / 2;

/// What a value may point at, or own: the bytes of text (`str` into a `String`), or the
/// elements of a sequence (a slice into a list or an array).
const BYTES: u8 = 1;
const ELEMS: u8 = 2;
const ALL: u8 = BYTES | ELEMS;

/// What ends when a scope ends, in the order it began: a local or a temporary is freed,
/// a deferred expression runs.
#[derive(Clone)]
enum Exit {
    Defer(Vec<LocalId>, Span, ir::Expr),
    Free(usize),
}

/// A block, or a statement with the temporaries it makes.
struct Scope {
    exits: Vec<Exit>,
    life: Life,
    /// The temporaries made in it are freed when it ends. The scope of a binding, as of a
    /// `match` arm, leaves them to the statement around it.
    temps: bool,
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
    /// For each closure, the captures (by position) of view variables that it points
    /// somewhere else.
    repoints: HashMap<FnId, Vec<usize>>,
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
    /// The blocks and statements being checked, innermost last: the locals and temporaries
    /// freed when each ends, and the deferred expressions it runs then, whose views must
    /// still be good.
    scopes: Vec<Scope>,
    /// For each loop being checked: how many scopes were open when it started.
    loop_defers: Vec<usize>,
    /// The temporary values met so far, by the expression that makes them: each one's place
    /// and type. A temporary's borrows have root `TEMP0` plus its number.
    temps: std::cell::RefCell<(Vec<(Span, Ty)>, HashMap<(usize, bool), usize>)>,
    /// The roots among them that stand for what a `lock()` gives: a value that others may
    /// change or free once the lock is given back.
    locked: std::cell::RefCell<Vec<usize>>,
    /// The locals and temporaries whose scope has ended, with where it ended; a declaration
    /// (or a temporary made again, in a loop) takes it out.
    freed: HashMap<usize, Life>,
    /// The captures of this closure that it points somewhere else.
    repointed: Vec<usize>,
    /// What freed values a value was found to point into, so that the views made from that
    /// value are not reported again.
    reported_freed: Vec<usize>,
    /// The uses being checked are those of deferred expressions, as the block exits.
    exiting: bool,
    /// The function's mutable views.
    exclusives: Vec<LocalId>,
    /// The locals that may point into others: views, locals held by pointer, and the
    /// closure's captures that alias others. No other local ever has a borrow, so a change
    /// looks only at these.
    pointers: Vec<LocalId>,
}

/// Checks one function; returns what it reports, the captures it may change and the view
/// captures it points somewhere else.
fn analyze(p: &Program, src: &Source, fid: FnId, shared: &mut Shared, quiet: bool) -> (Vec<Diagnostic>, Vec<usize>, Vec<usize>) {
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
        scopes: vec![],
        loop_defers: vec![],
        temps: Default::default(),
        locked: Default::default(),
        freed: HashMap::new(),
        repointed: vec![],
        reported_freed: vec![],
        exiting: false,
        exclusives: (0..n).filter(|&i| f.locals[i].by_ref && f.locals[i].mutable && matches!(f.locals[i].kind, LocalKind::View | LocalKind::Owning)).collect(),
        pointers,
    };
    mc.block(&f.body, &mut st);
    (mc.diags, mc.changed_captures, mc.repointed)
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

/// As `check`, for some functions only: changed bodies under `uni dev` (`check/hot.rs`), with
/// the closures they make among them.
pub fn check_fns(p: &Program, src: &Source, fids: &[FnId]) -> Vec<Diagnostic> {
    let mut out = vec![];
    let mut shared = Shared::default();
    for &fid in fids {
        if p.fns[fid].closure.is_none() {
            out.extend(analyze(p, src, fid, &mut shared, false).0);
        }
    }
    let mut done = HashSet::new();
    loop {
        let next = match shared.queue.pop() {
            Some(fid) => fid,
            None => match fids.iter().copied().find(|i| p.fns[*i].closure.is_some() && !done.contains(i)) {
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

/// A view into what a `lock()` gives, kept past the statement that locks it.
pub fn locked_view(at: Span) -> Diagnostic {
    Diagnostic::new("E0713", "a view of a locked value cannot outlive the statement that locks it", at, "the lock is released when this statement ends; copy what you need with `.copy()`")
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
        K::Builtin(b, args) if b.is_text_part() => return place_of(&args[0].expr),
        _ => return None,
    };
    let mut p = place_of(base)?;
    if !p.deep {
        p.path.push(seg);
    }
    Some(p)
}

/// The types of the `shared mut` objects a place is inside: `h.items` with `h` a
/// `shared mut Bag` is inside a `Bag`, and so is `h.inner.items` with `inner` a
/// `shared mut Inner` inside an `Inner` too.
fn shared_objects(e: &ir::Expr, out: &mut Vec<Ty>) {
    match &e.kind {
        K::Coerce(Coerce::SharedDeref, b) => {
            if let Ty::Shared(t, true) = &b.ty {
                if !out.contains(t) {
                    out.push((**t).clone());
                }
            }
            shared_objects(b, out);
        }
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(_, b) | K::Unwrap(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) => shared_objects(b, out),
        K::Builtin(Builtin::MapSlot | Builtin::MapGet | Builtin::ListFirst | Builtin::ListLast, args) => shared_objects(&args[0].expr, out),
        K::Iter(l) if l.gives_view() => shared_objects(&l.seq, out),
        _ => {}
    }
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
        self.open(Life::Block);
        for s in &b.stmts {
            self.stmt(s, st);
        }
        self.close(st);
    }

    fn open(&mut self, life: Life) {
        self.scopes.push(Scope { exits: vec![], life, temps: true });
    }

    /// The scope of bindings, such as those of a `match` arm, which frees them when it ends.
    fn open_bindings(&mut self) {
        self.scopes.push(Scope { exits: vec![], life: Life::Block, temps: false });
    }

    /// The innermost scope ends: what it holds is freed and its deferred expressions run, the
    /// last first.
    fn close(&mut self, st: &mut State) {
        let scope = self.scopes.pop().expect("a scope is open");
        self.exit(&scope.exits, scope.life, st, false);
    }

    /// A scope ends, in the state `st`. With `early`, by `return`, `?`, `break` or `continue`,
    /// while the code after it still sees it open.
    fn exit(&mut self, exits: &[Exit], life: Life, st: &mut State, early: bool) {
        for x in exits.iter().rev() {
            match x {
                Exit::Free(root) => self.free(*root, life, st, early),
                Exit::Defer(ids, at, e) => {
                    // The deferred expression uses its views now.
                    let was = std::mem::replace(&mut self.exiting, true);
                    for id in ids {
                        self.use_view(*id, *at, st);
                    }
                    self.exiting = was;
                    // What it moves is moved now, as the block ends.
                    if !st.dead {
                        self.deferred(e, st);
                    }
                }
            }
        }
    }

    /// A deferred expression runs as its block ends: it may not use what was moved since it
    /// was written, and what it moves is moved from then on. Each problem is reported once,
    /// however many ways out of the block there are.
    fn deferred(&mut self, e: &ir::Expr, st: &mut State) {
        let (was_defer, was_exiting) = (std::mem::replace(&mut self.in_defer, true), std::mem::replace(&mut self.exiting, true));
        let before = self.diags.len();
        self.open(Life::Statement);
        self.expr(e, st);
        self.close(st);
        let mut fresh = self.diags.split_off(before);
        fresh.retain(|d| !self.diags.iter().any(|o| o.code == d.code && o.span == d.span));
        self.diags.extend(fresh);
        self.in_defer = was_defer;
        self.exiting = was_exiting;
    }

    /// Leaving the scopes from `from` outwards, by `return`, `?`, `break` or `continue`, in
    /// the state `st` that leaves.
    fn exit_scopes(&mut self, from: usize, st: &mut State) {
        let open: Vec<(Vec<Exit>, Life)> = self.scopes[from.min(self.scopes.len())..].iter().rev().map(|s| (s.exits.clone(), s.life)).collect();
        for (exits, life) in open {
            self.exit(&exits, life, st, true);
        }
    }

    /// A local or a temporary that holds data is freed: the views into that data end. Unless
    /// `early`, its scope has ended, and a value made from it afterwards points at nothing.
    fn free(&mut self, root: usize, life: Life, st: &mut State, early: bool) {
        if !early {
            self.freed.insert(root, life);
        }
        if st.dead {
            return;
        }
        let owned = self.storage_of(root);
        if owned == 0 {
            return;
        }
        for k in 0..self.pointers.len() {
            let v = self.pointers[k];
            if v == root || st.stale[v].is_some() || !st.borrows[v].iter().any(|b| b.root == root) || self.held(v) & owned == 0 {
                continue;
            }
            st.stale[v] = Some(Stale { at: self.owner_span(root), owner: root, moved: false, why: Why::Freed(life) });
        }
    }

    /// A local is declared here: it is freed when the innermost scope ends, if it holds data.
    fn declared(&mut self, id: LocalId) {
        self.freed.remove(&id);
        let l = &self.f.locals[id];
        if l.kind == LocalKind::Owning && !l.by_ref && self.storage(&l.ty, &mut vec![]) != 0 {
            if let Some(s) = self.scopes.last_mut() {
                s.exits.push(Exit::Free(id));
            }
        }
    }

    /// `e` makes a new value that nothing owns yet: it is freed when the innermost scope ends,
    /// unless it is moved somewhere first, and a view into it ends then.
    fn note_temp(&mut self, e: &ir::Expr, views: bool) {
        let root = self.temp_root(e, views);
        self.freed.remove(&root);
        if let Some(s) = self.scopes.iter_mut().rev().find(|s| s.temps) {
            if !s.exits.iter().any(|x| matches!(x, Exit::Free(r) if *r == root)) {
                s.exits.push(Exit::Free(root));
            }
        }
    }

    /// The root of borrows of the temporary value `e`, or with `views`, of the array of views
    /// made for it (`Coerce::Views`).
    fn temp_root(&self, e: &ir::Expr, views: bool) -> usize {
        let mut t = self.temps.borrow_mut();
        // Expressions made by the checker may share a place in the source, so each is told
        // apart by where it is.
        let key = (e as *const ir::Expr as usize, views);
        if let Some(&i) = t.1.get(&key) {
            return TEMP0 + i;
        }
        let i = t.0.len();
        // The array of views owns its elements, the views, and nothing they point at.
        let ty = if views { Ty::List(Box::new(Ty::Void)) } else { e.ty.clone() };
        t.0.push((e.span, ty));
        t.1.insert(key, i);
        TEMP0 + i
    }

    fn temp_borrow(&self, e: &ir::Expr, views: bool) -> Borrow {
        Borrow { root: self.temp_root(e, views), path: vec![], deep: false }
    }

    /// Where a local is declared, or a temporary is made.
    fn owner_span(&self, root: usize) -> Span {
        if root >= TEMP0 {
            return self.temps.borrow().0[root - TEMP0].0;
        }
        self.f.locals[root].decl
    }

    /// Whether the function frees what `root` owns as it returns: a temporary, a local
    /// that owns its value or an `own` parameter.
    fn dies_on_return(&self, root: usize) -> bool {
        if root >= TEMP0 {
            return true;
        }
        let l = &self.f.locals[root];
        matches!(l.kind, LocalKind::Owning | LocalKind::Param(ParamMode::Own)) && !l.by_ref
    }

    /// Whether `root` is a parameter this function is lent for the call: read-only or `mut`.
    fn lent_param(&self, root: usize) -> bool {
        root < TEMP0 && matches!(self.f.locals[root].kind, LocalKind::Param(ParamMode::Read | ParamMode::Mut))
    }

    /// Whether `id` belongs to the caller, so that what is stored in it outlives this
    /// function: a `mut` parameter, or a variable of the enclosing function that this
    /// borrowed closure uses.
    fn outlives_call(&self, id: LocalId) -> bool {
        matches!(self.f.locals[id].kind, LocalKind::Param(ParamMode::Mut) | LocalKind::Capture(true))
    }

    /// Whether the value of `t` owns heap data or a handle, so that a value of it used where a
    /// view is expected is a view of it.
    fn owns(&self, t: &Ty, seen: &mut Vec<usize>) -> bool {
        match t {
            Ty::String | Ty::List(_) | Ty::Boxed(_) | Ty::Error | Ty::Fn(..) | Ty::Shared(..) | Ty::Weak(..) | Ty::Task(_) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) | Ty::Map(..) | Ty::Set(_) | Ty::CString | Ty::Param(_) | Ty::Any(_) => true,
            Ty::Option(e) | Ty::Array(e, _) => self.owns(e, seen),
            Ty::Result(a, b) => self.owns(a, seen) || self.owns(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.owns(t, seen)),
            Ty::Struct(id) => {
                if seen.contains(id) {
                    return false;
                }
                seen.push(*id);
                let s = &self.p.structs[*id];
                s.has_drop() || s.fields.iter().any(|f| self.owns(&f.ty, seen))
            }
            Ty::Enum(id) => {
                if seen.contains(&(usize::MAX - id)) {
                    return false;
                }
                seen.push(usize::MAX - id);
                let e = &self.p.enums[*id];
                e.has_drop() || e.variants.iter().any(|v| v.fields.iter().any(|f| self.owns(&f.ty, seen)))
            }
            _ => false,
        }
    }

    /// Whether `e` makes a new owned value: a temporary until it is moved somewhere.
    fn fresh(&self, e: &ir::Expr) -> bool {
        !matches!(e.kind, K::Move(_) | K::Closure(_)) && self.owns(&e.ty, &mut vec![]) && crate::codegen::produces_new(self.p, e)
    }

    /// What a value of `t` owns (`BYTES`, `ELEMS`): what a view into it may point at.
    fn storage(&self, t: &Ty, seen: &mut Vec<usize>) -> u8 {
        match t {
            Ty::String | Ty::CString | Ty::Error => BYTES,
            Ty::List(e) | Ty::Array(e, _) | Ty::Set(e) => ELEMS | self.storage(e, seen),
            Ty::Map(k, v) => ELEMS | self.storage(k, seen) | self.storage(v, seen),
            Ty::Boxed(e) | Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Mutex(e) | Ty::RwLock(e) | Ty::Channel(e) | Ty::Atomic(e) | Ty::Task(e) | Ty::Option(e) => self.storage(e, seen),
            Ty::Result(a, b) => self.storage(a, seen) | self.storage(b, seen),
            Ty::Tuple(ts) => ts.iter().fold(0, |k, t| k | self.storage(t, seen)),
            Ty::Struct(_) | Ty::Enum(_) => self.fields_kinds(t, seen, true),
            Ty::Param(_) | Ty::Any(_) | Ty::Fn(..) | Ty::Iter(_) => ALL,
            _ => 0,
        }
    }

    /// What the views in a value of `t` may point at (`BYTES`, `ELEMS`).
    fn pointees(&self, t: &Ty, seen: &mut Vec<usize>) -> u8 {
        match t {
            Ty::Str => BYTES,
            Ty::Slice(e) => ELEMS | self.pointees(e, seen),
            Ty::List(e) | Ty::Array(e, _) | Ty::Set(e) | Ty::Boxed(e) | Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Mutex(e) | Ty::RwLock(e) | Ty::Channel(e) | Ty::Atomic(e) | Ty::Task(e) | Ty::Option(e) => self.pointees(e, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.pointees(a, seen) | self.pointees(b, seen),
            Ty::Tuple(ts) => ts.iter().fold(0, |k, t| k | self.pointees(t, seen)),
            Ty::Struct(_) | Ty::Enum(_) => self.fields_kinds(t, seen, false),
            // A `fn` value kept in a variable or a field is an owned closure, and a value
            // boxed as `any I` is of a type with no views.
            Ty::Param(_) | Ty::Iter(_) => ALL,
            _ => 0,
        }
    }

    fn fields_kinds(&self, t: &Ty, seen: &mut Vec<usize>, storage: bool) -> u8 {
        let (key, fields): (usize, Vec<&Ty>) = match t {
            Ty::Struct(id) => (*id, self.p.structs[*id].fields.iter().map(|f| &f.ty).collect()),
            Ty::Enum(id) => (usize::MAX - id, self.p.enums[*id].variants.iter().flat_map(|v| v.fields.iter().map(|f| &f.ty)).collect()),
            _ => return 0,
        };
        if seen.contains(&key) {
            return 0;
        }
        seen.push(key);
        fields.into_iter().fold(0, |k, f| k | if storage { self.storage(f, seen) } else { self.pointees(f, seen) })
    }

    /// What `root` owns: what a view into it may point at.
    fn storage_of(&self, root: usize) -> u8 {
        if root >= TEMP0 {
            let ty = self.temps.borrow().0[root - TEMP0].1.clone();
            return self.storage(&ty, &mut vec![]);
        }
        self.storage(&self.f.locals[root].ty, &mut vec![])
    }

    /// What the local `v` may point at. A view of an owned value (`const first = names[0]`)
    /// may point at anything inside it.
    fn held(&self, v: LocalId) -> u8 {
        let l = &self.f.locals[v];
        if l.kind == LocalKind::View || (l.by_ref && !matches!(l.kind, LocalKind::Param(_))) {
            return ALL;
        }
        self.pointees(&l.ty, &mut vec![])
    }

    /// What the value of `e` may point at.
    fn value_held(&self, e: &ir::Expr) -> u8 {
        if self.owns(&e.ty, &mut vec![]) && !self.fresh(e) && !matches!(e.kind, K::Move(_)) {
            return ALL;
        }
        self.pointees(&e.ty, &mut vec![])
    }

    /// Where the life of what `life` frees ends, for a message.
    fn life_end(life: Life) -> &'static str {
        match life {
            Life::Block => "at the end of its block",
            Life::Statement => "at the end of its statement",
            Life::Element => "before the iterator chain moves on to the next element",
        }
    }

    /// A block, `match` or iterator chain gives its value: it may not point into what was
    /// freed as it ended (E0318). `end` says when that was.
    fn check_freed_value(&mut self, e: &ir::Expr, at: Span, end: &str, st: &State) {
        if st.dead || !self.holds_pointer(&e.ty, &mut vec![]) || self.freed.is_empty() {
            return;
        }
        let held = self.value_held(e);
        let r = self.refs_of(&[e], st, false);
        let Some(root) = r.borrows.iter().map(|b| b.root).find(|root| self.freed.contains_key(root) && !self.reported_freed.contains(root) && self.storage_of(*root) & held != 0) else { return };
        let d = if self.temporary(root) {
            Diagnostic::new("E0318", format!("this value points into a temporary value, which is freed {}", end), at, "a view into it, used after it is freed")
                .related(self.owner_span(root), "the temporary value")
        } else {
            let owner = self.name(root);
            Diagnostic::new("E0318", format!("this value points into `{}`, which is freed {}", owner, end), at, format!("a view into `{}`, used after `{}` is freed", owner, owner))
                .related(self.owner_span(root), format!("`{}` is declared here", owner))
        };
        self.diags.push(d);
        self.reported_freed.push(root);
    }

    /// `return value`: the function frees its locals and temporaries as it returns, so the
    /// value may not point into them (E0304).
    fn returned(&mut self, e: &ir::Expr, st: &State) {
        if st.dead || !self.holds_pointer(&e.ty, &mut vec![]) {
            return;
        }
        let held = if self.f.ret_ref { ALL } else { self.value_held(e) };
        let r = self.refs_of(&[e], st, false);
        if self.keeps_locked(&r, held, e.span) {
            return;
        }
        let Some(root) = r.borrows.iter().map(|b| b.root).find(|r| self.dies_on_return(*r) && self.storage_of(*r) & held != 0) else { return };
        let fname = self.fn_label();
        let d = if self.temporary(root) {
            Diagnostic::new("E0304", "cannot return a view of a temporary value", e.span, format!("this value is freed when {} returns", fname)).related(self.owner_span(root), "the temporary value")
        } else {
            let l = &self.f.locals[root];
            Diagnostic::new("E0304", format!("cannot return a view of `{}`, which is freed when {} returns", l.name, fname), e.span, "this refers to a local value").related(l.decl, "owned by this function")
        };
        self.diags.push(d);
    }

    /// What is kept past the statement points into a locked value, which others may change or
    /// free once the lock is given back (E0713). `held` is what the keeper may point at.
    fn keeps_locked(&mut self, r: &Refs, held: u8, value: Span) -> bool {
        let locked = self.locked.borrow();
        if !r.borrows.iter().any(|b| locked.contains(&b.root) && self.storage_of(b.root) & held != 0) {
            return false;
        }
        drop(locked);
        if !self.diags.iter().any(|d| d.code == "E0713" && d.span == value) {
            self.diags.push(locked_view(value));
        }
        true
    }

    /// The function, as a message names it.
    fn fn_label(&self) -> String {
        if self.f.closure.is_some() {
            "the closure".to_string()
        } else {
            format!("`{}`", self.f.name)
        }
    }

    /// A value goes into `target`, which belongs to the caller: it may not point into what
    /// this function frees as it returns (E0318).
    fn escapes(&mut self, target: LocalId, r: &Refs, value: Span, st: &State) {
        if st.dead || !self.outlives_call(target) {
            return;
        }
        let held = self.held(target);
        // A closure's parameter is lent to it by whoever calls it, for that call: a variable of
        // the enclosing function may not keep a view of it. A named function's caller sees a
        // `mut` argument take a view of another; a closure's caller sees only its type, and the
        // enclosing function never learns what its variable now points into (it read freed
        // memory: a `String` the caller made for the call, a list's element cleared after).
        let lent = self.f.closure.is_some() && matches!(self.f.locals[target].kind, LocalKind::Capture(true));
        let Some(root) = r.borrows.iter().map(|b| b.root).find(|r| {
            if self.dies_on_return(*r) {
                return self.storage_of(*r) & held != 0;
            }
            // What the parameter owns, or, itself a view (a `str`), what it points at.
            lent && self.lent_param(*r) && (self.storage_of(*r) | self.held(*r)) & held != 0
        }) else {
            return;
        };
        let (tname, fname) = (self.name(target), self.fn_label());
        let whose = if self.f.closure.is_some() { "the enclosing function" } else { "the caller" };
        if !self.dies_on_return(root) {
            let oname = self.name(root);
            let d = Diagnostic::new("E0318", format!("`{}` would point into `{}`, which the closure has only while it is called", tname, oname), value, format!("this points into `{}`; `.copy()` makes a value `{}` can keep", oname, tname))
                .related(self.owner_span(root), format!("`{}` is lent by the closure's caller, for the call", oname))
                .related(self.f.locals[target].decl, format!("`{}` belongs to {}, and outlives the call", tname, whose));
            self.diags.push(d);
            return;
        }
        let d = if self.temporary(root) {
            Diagnostic::new("E0318", format!("`{}` would point into a value that is freed at the end of this statement", tname), value, "this value is new, and nothing keeps it")
        } else {
            let oname = self.name(root);
            Diagnostic::new("E0318", format!("`{}` would point into `{}`, which is freed when {} returns", tname, oname, fname), value, format!("this points into `{}`", oname))
                .related(self.owner_span(root), format!("`{}` belongs to {}", oname, fname))
        };
        self.diags.push(d.related(self.f.locals[target].decl, format!("`{}` belongs to {}, and outlives the call", tname, whose)));
    }

    /// A value goes into data that outlives the statement: `vs.push(v)`, `vs[i] = v`,
    /// `t.0 = v`, or a `mut` argument. The data now points where the value points.
    fn store_into(&mut self, place: &ir::Expr, r: &Refs, value: Span, st: &mut State) {
        if st.dead || r.borrows.is_empty() {
            return;
        }
        let Some(p) = place_of(place) else { return };
        if self.keeps_locked(r, self.held(p.root), value) {
            return;
        }
        let targets: Vec<LocalId> = if self.f.locals[p.root].kind == LocalKind::View || self.exclusive(p.root) {
            st.borrows[p.root].iter().map(|b| b.root).filter(|r| *r < TEMP0).collect()
        } else {
            vec![p.root]
        };
        for t in targets {
            self.escapes(t, r, value, st);
            if self.pointers.binary_search(&t).is_err() {
                continue;
            }
            let held = self.held(t);
            let mut cur = st.borrows[t].clone();
            let mut gone = None;
            for b in &r.borrows {
                if b.root != t && self.storage_of(b.root) & held != 0 && !cur.contains(b) {
                    if let Some(life) = self.freed.get(&b.root) {
                        gone = Some((b.root, *life));
                    }
                    cur.push(b.clone());
                }
            }
            st.borrows.set(t, cur);
            if let (Some((root, life)), None) = (gone, &st.stale[t]) {
                st.stale[t] = Some(Stale { at: self.owner_span(root), owner: root, moved: false, why: Why::Freed(life) });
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
        let copied = self.src.with_suffix(m.at, ".copy()").0;
        if m.into_fn.as_deref() == Some(CLOSURE) || !m.copyable {
            // Copying inside the closure would still move the original into it.
            self.diags.push(d);
            return;
        }
        d = d.suggestion(
            format!("keep both: change `{}` to `{}` on line {}", moved_text, copied, self.line(m.at)),
            vec![edit(m.at, copied)],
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
            K::Iter(l) if l.gives_view() => self.reaches_shared(&l.seq),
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
        // An array of views made for a call, freed when its statement ends.
        if let K::Coerce(Coerce::Views, _) = e.kind {
            out.borrows.push(self.temp_borrow(e, true));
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
                    self.refs_into(&a.expr, st, out);
                } else if is_view_type(&a.expr.ty) {
                    // A view given to generic code as an owned value, as `T` with `T = str`.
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
            // A value wrapped in another takes along what it points into.
            K::Coerce(Coerce::Some | Coerce::Ok | Coerce::Err | Coerce::ToAny(_) | Coerce::FnModes(_), b) => self.refs(b, st, false, out),
            K::Coerce(_, b) | K::Try(b, _) | K::Unwrap(b) | K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) => {
                self.refs_into(b, st, out)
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
                            self.refs_into(a, st, out);
                        }
                    }
                }
            }
            K::Builtin(b, _) if b.is_lock() => {
                let at = self.temp_borrow(e, false);
                let mut locked = self.locked.borrow_mut();
                if !locked.contains(&at.root) {
                    locked.push(at.root);
                }
                out.borrows.push(at);
            }
            K::Builtin(b, args) => {
                if b.is_text_part() || matches!(b, Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast) {
                    self.refs_into(&args[0].expr, st, out);
                } else if is_view_type(&e.ty) {
                    args_of(args, out);
                }
            }
            K::Iter(l) => {
                if self.fresh(&l.seq) {
                    out.borrows.push(self.temp_borrow(&l.seq, false));
                }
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

    /// What a view into the value of `b` points into: `b` itself when nothing owns it yet,
    /// and what `b` points into.
    fn refs_into(&self, b: &ir::Expr, st: &State, out: &mut Refs) {
        // An empty list or array made here owns no memory: a view of it (`[]` given as a
        // `[T]`) points at nothing that is freed, and may be returned.
        if matches!(&b.kind, K::ListLit(items) | K::Array(items) if items.is_empty()) {
            return;
        }
        if self.fresh(b) {
            out.borrows.push(self.temp_borrow(b, false));
        }
        self.refs(b, st, false, out);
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
        self.bind_from(local, from, path, element, from.first().map(|e| e.span), st)
    }

    /// The parameter of a step in an iterator chain over `from`: what the chain goes through,
    /// and what the steps before made of it. A lock taken for the first is held until the
    /// chain's statement ends, and one taken in a step only until the step has its value.
    fn bind_step(&mut self, local: LocalId, from: &[&ir::Expr], st: &mut State) {
        if !st.dead && from.len() > 1 && self.points(local) {
            let through = self.refs_of(&from[..1], st, true);
            for step in &from[1..] {
                let mut r = self.refs_of(&[*step], st, true);
                r.borrows.retain(|b| !through.borrows.iter().any(|t| t.root == b.root));
                self.keeps_locked(&r, self.held(local), step.span);
            }
        }
        self.bind_from(local, from, &[], true, None, st)
    }

    /// Whether a local is a view, or holds views.
    fn points(&self, local: LocalId) -> bool {
        let l = &self.f.locals[local];
        l.by_ref || ((l.kind == LocalKind::View || is_view_type(&l.ty)) && self.holds_pointer(&l.ty, &mut vec![]))
    }

    /// `kept` is where the value is, for a local that outlives the locks taken in it.
    fn bind_from(&mut self, local: LocalId, from: &[&ir::Expr], path: &[u32], element: bool, kept: Option<Span>, st: &mut State) {
        if st.dead {
            return;
        }
        // Set only where they change, so that the state stays shared with others (`Locals`).
        st.stale.set(local, None);
        st.moved.set(local, vec![]);
        let l = &self.f.locals[local];
        let points = self.points(local);
        let mut r = if points { self.refs_of(from, st, true) } else { Refs::default() };
        // A view of a value that nothing owns, such as the element of a list being made for
        // the loop, or a binding into a `match` on a call, points into that temporary.
        if points && (l.by_ref || l.kind == LocalKind::View || element) {
            for e in from {
                if self.fresh(e) {
                    r.borrows.push(self.temp_borrow(e, false));
                }
            }
        }
        for b in r.borrows.iter_mut().chain(r.via.iter_mut()) {
            if !b.deep {
                b.path.extend_from_slice(path);
                b.deep = element;
            }
        }
        let held = self.held(local);
        if let Some(at) = kept {
            self.keeps_locked(&r, held, at);
        }
        // A value made from something already freed points at nothing.
        if let Some((root, life)) = r.borrows.iter().find_map(|b| self.freed.get(&b.root).map(|l| (b.root, *l))).filter(|(root, _)| *root != local && !self.reported_freed.contains(root) && self.storage_of(*root) & held != 0) {
            st.stale[local] = Some(Stale { at: self.owner_span(root), owner: root, moved: false, why: Why::Freed(life) });
        }
        st.borrows.set(local, r.borrows);
        st.via.set(local, r.via);
        if self.exclusive(local) {
            self.into_shared[local] = from.iter().any(|e| self.reaches_shared(e));
        }
    }

    fn name(&self, id: LocalId) -> String {
        match self.f.locals.get(id) {
            Some(l) => l.name.clone(),
            None => "a temporary value".to_string(),
        }
    }

    /// Whether `root` is a value with no name of its own: a temporary, or a hidden local
    /// that holds one, such as the value a `match` on a call looks at.
    fn temporary(&self, root: usize) -> bool {
        root >= TEMP0 || self.f.locals[root].name == "_"
    }

    /// A view is read, or written through: its owner must not have changed since it was made.
    fn use_view(&mut self, id: LocalId, span: Span, st: &State) {
        if st.dead || self.reported_stale[id] {
            return;
        }
        let Some(s) = &st.stale[id] else { return };
        self.reported_stale[id] = true;
        if let Why::Freed(life) = s.why {
            let s = s.clone();
            self.freed_view_used(id, &s, life, span);
            return;
        }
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
                    format!("keep a copy: change `{}` to `{}` on line {}", text, self.src.with_suffix(init, ".copy()").0, self.line(init)),
                    self.src.with_suffix(init, ".copy()").1,
                );
            }
        }
        self.diags.push(d);
    }

    /// A view is used after what it points into was freed (E0318).
    fn freed_view_used(&mut self, id: LocalId, s: &Stale, life: Life, span: Span) {
        let view = self.name(id);
        let decl = self.f.locals[id].decl;
        let (message, label, note) = if self.temporary(s.owner) {
            (
                format!("`{}` is used after the value it points into was freed", view),
                if self.exiting { "deferred to the end of the block, after that value was freed".to_string() } else { format!("`{}` points into that value", view) },
                format!("this value is freed {}", Self::life_end(life)),
            )
        } else {
            let owner = self.name(s.owner);
            (
                format!("`{}` is used after `{}` was freed", view, owner),
                if self.exiting { format!("deferred to the end of the block, after `{}` was freed", owner) } else { format!("`{}` points into `{}`", view, owner) },
                format!("`{}` is freed {}", owner, Self::life_end(life)),
            )
        };
        self.diags.push(Diagnostic::new("E0318", message, span, label).related(s.at, note).related(decl, format!("`{}` is a view, not a copy", view)));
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
        if !self.quiet {
            self.other_handles(args);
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
        // A `mut` argument that holds views may be given what the other arguments point into,
        // as `vs.push(s)` or `add(mut vs, s)` do: from now on it points there too.
        for (i, a) in args.iter().enumerate() {
            if a.mode != ParamMode::Mut || !is_view_type(&a.expr.ty) {
                continue;
            }
            for (j, b) in args.iter().enumerate() {
                // A closure passed to the call is not kept: only an owned one could be.
                if i == j || matches!(b.expr.kind, K::Closure(_)) || matches!(b.expr.ty, Ty::Fn(..)) {
                    continue;
                }
                let mut r = Refs::default();
                match b.mode {
                    ParamMode::Own => self.refs(&b.expr, st, false, &mut r),
                    _ => self.refs_into(&b.expr, st, &mut r),
                }
                self.store_into(&a.expr, &r, b.expr.span, st);
            }
        }
        for a in args {
            if a.mode == ParamMode::Mut {
                self.changed(&a.expr, span, false, st);
            }
        }
    }

    /// A call is given a place inside a `shared mut` object as `mut` (`mut h.items`, or
    /// `h.update()` with `fn update(mut self)`), and another argument the call reads is, or
    /// holds, a handle to an object of the same type, which may be the same one (E0208). The
    /// call would reach the place two ways at once: through the handle it could read the
    /// place while changing it, or keep a view of it that the change frees.
    fn other_handles(&mut self, args: &[ir::Arg]) {
        for (i, a) in args.iter().enumerate() {
            if a.mode != ParamMode::Mut {
                continue;
            }
            let mut objects = vec![];
            shared_objects(&a.expr, &mut objects);
            if objects.is_empty() {
                continue;
            }
            for (j, b) in args.iter().enumerate() {
                // A value given to the call to keep, as `push` keeps it, is not looked into.
                // Neither is a closure: what it does through a handle is checked as it runs, a
                // change against what the call holds and a view against what it was lent.
                if i == j || b.mode == ParamMode::Own || matches!(b.expr.kind, K::Closure(_)) {
                    continue;
                }
                let Some(t) = objects.iter().find(|t| self.reaches_handle(&b.expr.ty, t, &mut vec![])) else { continue };
                let name = match t {
                    Ty::Struct(id) => self.p.structs[*id].name.clone(),
                    Ty::Enum(id) => self.p.enums[*id].name.clone(),
                    _ => "?".to_string(),
                };
                let note = format!("this can reach a `shared mut {}`, which may be the same object; pass what the call needs instead", name);
                self.diags.push(
                    Diagnostic::new("E0208", format!("this call changes a `shared mut {}` object while another argument may reach the same object", name), a.expr.span, "changed by the call")
                        .related(b.expr.span, note),
                );
                break;
            }
        }
    }

    /// Whether a value of `t` is, or holds, a handle through which an object of type `obj`
    /// may be changed or viewed: a `shared mut` or `weak mut` handle to one.
    fn reaches_handle(&self, t: &Ty, obj: &Ty, seen: &mut Vec<usize>) -> bool {
        match t {
            Ty::Shared(e, m) | Ty::Weak(e, m) => (*m && **e == *obj) || self.reaches_handle(e, obj, seen),
            Ty::Array(e, _) | Ty::List(e) | Ty::Slice(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) | Ty::Mutex(e) | Ty::RwLock(e) => self.reaches_handle(e, obj, seen),
            Ty::Result(a, b) | Ty::Map(a, b) => self.reaches_handle(a, obj, seen) || self.reaches_handle(b, obj, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.reaches_handle(t, obj, seen)),
            Ty::Struct(id) => {
                if seen.contains(id) {
                    return false;
                }
                seen.push(*id);
                self.p.structs[*id].fields.iter().any(|f| self.reaches_handle(&f.ty, obj, seen))
            }
            Ty::Enum(id) => {
                if seen.contains(&(usize::MAX - id)) {
                    return false;
                }
                seen.push(usize::MAX - id);
                self.p.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| self.reaches_handle(&f.ty, obj, seen)))
            }
            _ => false,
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
        self.loop_defers.push(self.scopes.len());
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
                // A variable of the enclosing function that this closure points elsewhere.
                if let Some(k) = self.f.closure.as_ref().and_then(|caps| caps.iter().position(|(c, by_ref)| *c == id && *by_ref)) {
                    if !self.repointed.contains(&k) {
                        self.repointed.push(k);
                    }
                }
                if self.outlives_call(id) {
                    let r = self.refs_of(&[value], st, false);
                    self.escapes(id, &r, value.span, st);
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
        // The data the place is in now points where the value points, and a map where its
        // key points. An owned value is moved or copied in, and points at nothing else.
        let mut r = if is_view_type(&place.ty) { self.refs_of(&[value], st, false) } else { Refs::default() };
        if let K::Index(b, k) = &place.kind {
            if matches!(&b.ty, Ty::Map(key, _) if is_view_type(key)) {
                self.refs(k, st, false, &mut r);
            }
        }
        self.store_into(place, &r, value.span, st);
        match &place.kind {
            // `map[key] = value` may add an entry, which changes the map itself.
            K::Index(b, _) if matches!(b.ty, Ty::Map(..)) => self.changed(b, span, false, st),
            _ => self.changed(place, span, false, st),
        }
    }

    fn stmt(&mut self, s: &ir::Stmt, st: &mut State) {
        // A `const` or `var` keeps the temporaries of its value until its block ends, with the
        // value; a block or a deferred expression has scopes of its own. Any other statement
        // frees its temporaries when it ends.
        if matches!(s, ir::Stmt::Let { .. } | ir::Stmt::LetTuple { .. } | ir::Stmt::Block(_) | ir::Stmt::Defer(_) | ir::Stmt::Break | ir::Stmt::Continue) {
            self.stmt_inner(s, st);
            return;
        }
        self.open(Life::Statement);
        self.stmt_inner(s, st);
        self.close(st);
    }

    fn stmt_inner(&mut self, s: &ir::Stmt, st: &mut State) {
        match s {
            ir::Stmt::Let { local, init } => {
                let me = if self.exclusive(*local) { Some(*local) } else { None };
                let was = std::mem::replace(&mut self.binding, me);
                self.consumed(init, st, Some(*local), None);
                self.binding = was;
                self.declared(*local);
                self.bind(*local, &[init], st);
                if matches!(init.kind, K::Local(_) | K::Field(..) | K::TupleField(..) | K::Index(..) | K::SliceRange(..) | K::Unwrap(_)) {
                    self.init[*local] = Some(init.span);
                }
            }
            ir::Stmt::LetTuple { locals, init, .. } => {
                self.consumed(init, st, None, None);
                for (k, l) in locals.iter().enumerate() {
                    if let Some(l) = l {
                        self.declared(*l);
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
                // A binding that takes the value out of a temporary owns it until the block ends.
                self.open_bindings();
                if let Some((l, opt)) = binding {
                    self.declared(l);
                    self.bind_part(l, &[opt], &[0xF_0001], false, &mut a);
                }
                self.block(then, &mut a);
                self.close(&mut a);
                let mut b = st.clone();
                if let Some(e) = els {
                    self.block(e, &mut b);
                }
                *st = merge(&a, &b);
            }
            ir::Stmt::While { cond, body } => self.looped(st, None, |mc, s| {
                // The condition's temporaries are freed before the body runs.
                mc.open(Life::Statement);
                mc.expr(cond, s);
                mc.close(s);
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
                    mc.open_bindings();
                    if let Some(e) = elem {
                        mc.declared(*e);
                        mc.bind_part(*e, &[seq], &[], true, s);
                    }
                    mc.block(body, s);
                    mc.close(s);
                });
            }
            ir::Stmt::ForSource { source, seq, body, first, second } => {
                if let ir::IterSource::Split(sep) = source {
                    self.expr(sep, st);
                }
                self.expr(seq, st);
                let going = self.seq_of(seq, st);
                self.looped(st, going, |mc, s| {
                    mc.open_bindings();
                    for l in [first, second].into_iter().flatten() {
                        mc.declared(*l);
                        mc.bind_part(*l, &[seq], &[], true, s);
                    }
                    mc.block(body, s);
                    mc.close(s);
                });
            }
            ir::Stmt::Block(b) => self.block(b, st),
            // Checked where it is written: it may only use what is still there then. What it
            // changes is changed when the block ends, after every view made in it.
            // What it moves is moved when the block ends, so it is checked here on a copy of
            // the state.
            ir::Stmt::Defer(e) => {
                let was = std::mem::replace(&mut self.in_defer, true);
                self.open(Life::Statement);
                let mut copy = st.clone();
                self.expr(e, &mut copy);
                self.close(&mut copy);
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
                if let Some(top) = self.scopes.last_mut() {
                    top.exits.push(Exit::Defer(views, e.span, e.clone()));
                }
            }
            ir::Stmt::Match(m) => self.match_(m, st),
            ir::Stmt::Return(e) => {
                if let Some(e) = e {
                    self.consumed(e, st, None, None);
                    self.returned(e, st);
                }
                let mut after = st.clone();
                self.exit_scopes(0, &mut after);
                st.dead = true;
            }
            ir::Stmt::Await { dest, task, .. } => {
                self.consumed(task, st, None, None);
                self.awaited(task.span, st);
                if let Some(d) = dest {
                    // Declared in the block around the statement.
                    let n = self.scopes.len();
                    if n >= 2 {
                        let top = self.scopes.pop().unwrap();
                        self.declared(*d);
                        self.scopes.push(top);
                    }
                    self.bind(*d, &[], st);
                }
            }
            ir::Stmt::Break | ir::Stmt::Continue => {
                let from = self.loop_defers.last().copied().unwrap_or(0);
                self.exit_scopes(from, st);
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
            let (_, found, repoints) = analyze(self.p, self.src, c.fid, self.shared, true);
            self.shared.changes.insert(c.fid, found);
            self.shared.repoints.insert(c.fid, repoints);
        }
        for k in self.shared.changes[&c.fid].clone() {
            if let Some(x) = c.captures.get(k) {
                self.changed(x, span, false, st);
            }
        }
        // A view variable the closure points elsewhere may point into anything it uses.
        for k in self.shared.repoints.get(&c.fid).cloned().unwrap_or_default() {
            let Some(x) = c.captures.get(k) else { continue };
            let others: Vec<&ir::Expr> = c.captures.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, y)| y).collect();
            let r = self.refs_of(&others, st, true);
            self.store_into(x, &r, span, st);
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
            // A binding that takes its value out of the matched value owns it until the arm ends.
            self.open_bindings();
            for (b, path) in binds {
                self.declared(b);
                // The rest of a chain runs while the locks its start took are held.
                let kept = if m.chain { None } else { Some(m.scrut.span) };
                self.bind_from(b, &[&m.scrut], &path, false, kept, &mut s);
            }
            if let Some(g) = &arm.guard {
                // The guard's temporaries are freed before the arm runs.
                self.open(Life::Statement);
                self.expr(g, &mut s);
                self.close(&mut s);
                before = merge(&before, &s);
            }
            match &arm.body {
                ir::ArmBody::Block(b) => self.block(b, &mut s),
                ir::ArmBody::Expr(e) => self.consumed(e, &mut s, None, None),
            }
            self.close(&mut s);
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
        if self.fresh(e) {
            self.note_temp(e, false);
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
            | K::Unwrap(b)
            | K::ErrorNew(b)
            | K::WeakNew(b)
            | K::AddrOf(b)
            | K::Deref(b)
            | K::HandleCopy(b, _) => {
                self.expr(b, st)
            }
            K::Coerce(c, b) => {
                self.expr(b, st);
                if *c == Coerce::Views {
                    self.note_temp(e, true);
                }
            }
            // An error passed on leaves every block, running their deferred expressions.
            K::Try(b, _) => {
                self.expr(b, st);
                let mut after = st.clone();
                self.exit_scopes(0, &mut after);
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
                for n in l.counts() {
                    self.expr(n, st);
                }
                // The steps run once per element.
                self.looped(st, going, |mc, s| {
                    // What a step makes is freed before the next element.
                    mc.open(Life::Element);
                    let mut from: Vec<&ir::Expr> = vec![&l.seq];
                    for stage in l.stages.iter().filter(|s| !s.kind.counts()) {
                        if let Some(p) = stage.param {
                            mc.declared(p);
                            mc.bind_step(p, &from, s);
                        }
                        if let Some(b) = &stage.body {
                            mc.consumed(b, s, None, None);
                            if stage.kind == ir::StageKind::Map {
                                from.push(b);
                            }
                        }
                    }
                    if let Some(p) = l.param {
                        mc.declared(p);
                        mc.bind_step(p, &from, s);
                    }
                    if let Some(b) = &l.body {
                        mc.expr(b, s);
                    }
                    mc.close(s);
                });
                self.check_freed_value(e, e.span, "before the iterator chain moves on to the next element", st);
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
            K::Match(m) => {
                self.match_(m, st);
                self.check_freed_value(e, e.span, "when its arm ends", st);
            }
            K::Block(b, tail) => {
                self.open(Life::Block);
                for s in &b.stmts {
                    self.stmt(s, st);
                }
                let mut kept = vec![];
                if let Some(t) = tail {
                    self.open(Life::Block);
                    self.consumed(t, st, None, None);
                    // The temporaries of a value that is a view belong to the statement
                    // around the block; those of an owned value are freed with the block.
                    if self.owns(&t.ty, &mut vec![]) {
                        self.close(st);
                    } else {
                        kept = self.scopes.pop().map(|s| s.exits).unwrap_or_default();
                    }
                }
                self.close(st);
                // They go where a temporary made here would: not to the bindings of a `match`
                // arm around the block, which are freed as the arm ends.
                if let Some(outer) = self.scopes.iter_mut().rev().find(|s| s.temps) {
                    outer.exits.extend(kept);
                }
                if let Some(t) = tail {
                    // A `match` on a new value is a block that holds the value.
                    let end = if matches!(t.kind, K::Match(_)) { "when the `match` ends" } else { "at the end of its block" };
                    self.check_freed_value(e, t.span, end, st);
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
