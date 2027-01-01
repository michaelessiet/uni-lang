//! The program generator: random, well-typed, terminating Uni programs.
//!
//! A program is a few types (structs, enums, a generic enum and struct, an interface, error
//! types), helper functions, and functions made of random statements. Every function takes a
//! `mut t: Trace` and mixes the values it computes into it, so the trace printed at the end of
//! `main` is a checksum of what the program did. Functions only `main` calls also print.
//!
//! Programs are valid by construction: the generator keeps the variables in scope with their
//! types and states (moved, frozen while a view or a loop uses them), copies owned values unless
//! it moves a variable it will not use again, guards every operation that could trap (overflow,
//! division, indexing, casts) and bounds every loop and recursion.

use crate::rng::Rng;
use std::collections::BTreeSet;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum IntK {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

const INTS: [IntK; 8] = [IntK::I8, IntK::I16, IntK::I32, IntK::I64, IntK::U8, IntK::U16, IntK::U32, IntK::U64];

impl IntK {
    pub fn name(self) -> &'static str {
        match self {
            IntK::I8 => "i8",
            IntK::I16 => "i16",
            IntK::I32 => "i32",
            IntK::I64 => "i64",
            IntK::U8 => "u8",
            IntK::U16 => "u16",
            IntK::U32 => "u32",
            IntK::U64 => "u64",
        }
    }
    fn bits(self) -> u32 {
        match self {
            IntK::I8 | IntK::U8 => 8,
            IntK::I16 | IntK::U16 => 16,
            IntK::I32 | IntK::U32 => 32,
            IntK::I64 | IntK::U64 => 64,
        }
    }
    fn signed(self) -> bool {
        matches!(self, IntK::I8 | IntK::I16 | IntK::I32 | IntK::I64)
    }
    fn min(self) -> i128 {
        if self.signed() {
            -(1i128 << (self.bits() - 1))
        } else {
            0
        }
    }
    fn max(self) -> i128 {
        if self.signed() {
            (1i128 << (self.bits() - 1)) - 1
        } else {
            (1i128 << self.bits()) - 1
        }
    }
    /// A mask that keeps a product of two masked values inside the type.
    fn mul_mask(self) -> i128 {
        let half = if self.signed() { self.bits() / 2 - 1 } else { self.bits() / 2 };
        (1i128 << half) - 1
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrT {
    /// The built-in `Error`.
    Error,
    /// `Fail`, an enum that implements `Display`.
    Fail,
    /// `AppErr`, which has a `from` for `Fail` and for `Error`.
    App,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Ty {
    Int(IntK),
    F64,
    F32,
    Bool,
    Char,
    Str,
    String,
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Set(Box<Ty>),
    Arr(Box<Ty>, usize),
    Slice(Box<Ty>),
    Opt(Box<Ty>),
    Tuple(Vec<Ty>),
    Struct(usize),
    Enum(usize),
    /// The generic enum `Wrap<T>`.
    Wrap(Box<Ty>),
    /// The generic struct `Cell<T>`.
    Cell(Box<Ty>),
    Boxed(Box<Ty>),
    /// `shared mut S` of a struct.
    Shared(usize),
    Res(Box<Ty>, ErrT),
    /// `fn(A): R`.
    Func(Box<Ty>, Box<Ty>),
}

/// Whether the text is a variable or a field of one, and not a value made on the spot.
fn is_place(e: &str) -> bool {
    e.starts_with(|c: char| c.is_ascii_lowercase()) && e.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

fn i64t() -> Ty {
    Ty::Int(IntK::I64)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Read,
    Mut,
    Own,
}

#[derive(Clone, Debug)]
struct Param {
    name: String,
    ty: Ty,
    mode: Mode,
}

#[derive(Clone, Debug)]
struct Field {
    name: String,
    ty: Ty,
    default: Option<String>,
}

#[derive(Clone, Debug)]
struct SDef {
    name: String,
    fields: Vec<Field>,
    plain: bool,
    display: bool,
    scorer: bool,
    /// `fn mN(self): i64` methods.
    methods: Vec<String>,
    /// A `fn bump(mut self, k: i64)` method that changes an `i64` field.
    bump: Option<String>,
    /// Declares `drop`, and the `copy` that lets the generator copy it as before.
    drop: bool,
}

#[derive(Clone, Debug)]
struct EDef {
    name: String,
    variants: Vec<(String, Vec<(String, Ty)>)>,
    plain: bool,
}

#[derive(Clone, Debug)]
struct FSig {
    name: String,
    params: Vec<Param>,
    ret: Option<Ty>,
    /// Takes `mut t: Trace` first.
    trace: bool,
    cost: u64,
    is_async: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum VK {
    Const,
    Var,
    /// A read-only parameter or another view: read, never moved or changed.
    View,
    MutParam,
}

#[derive(Clone, Debug)]
struct Var {
    name: String,
    ty: Ty,
    kind: VK,
    moved: bool,
    frozen: u32,
    excluded: bool,
    loop_depth: u32,
}

/// A closure boundary: the scopes below `scope` are captured.
#[derive(Clone, Copy)]
struct Barrier {
    scope: usize,
    owned: bool,
    may_change: bool,
}

#[derive(Default)]
struct Fctx {
    scopes: Vec<Vec<Var>>,
    barriers: Vec<Barrier>,
    counter: u32,
    ret: Option<Ty>,
    trace: bool,
    print: bool,
    loops: u32,
    mult: u64,
    cost: u64,
    pending: Vec<String>,
    is_async: bool,
    /// Index of the function being generated: it may call functions before it.
    index: usize,
    no_return: u32,
    no_hoist: u32,
    /// Inside a method body: no method calls, which could recurse.
    no_methods: bool,
    /// Variables the expressions generated since the last `take_touched` read.
    touched: Vec<(usize, usize)>,
    /// Variables an earlier part of the statement may still point into: read in place, not
    /// copied. A later part may not move them, as in `v == (if c { v } else { w })` (E0208).
    lent: Vec<(usize, usize)>,
    /// Freeze what the next `flush_pending` finds touched: the scrutinee of a `match` or
    /// `if const`, whose bindings may view into it.
    auto_freeze: bool,
    /// Moves are made only in a declaration, a `return` or a `push`, whose single value is
    /// evaluated after everything it reads.
    may_move: u32,
    freeze_stack: Vec<Vec<(usize, usize)>>,
}

/// Which parts of the language a program uses. Each is on with some probability, so that a bug
/// in one feature does not hide the rest, and `--without` can turn one off.
#[derive(Clone, Debug)]
pub struct Features {
    pub floats: bool,
    pub strings: bool,
    pub collections: bool,
    pub maps: bool,
    pub structs: bool,
    pub enums: bool,
    pub generics: bool,
    pub generic_enum_in_generic: bool,
    pub interfaces: bool,
    pub results: bool,
    pub closures: bool,
    pub shared: bool,
    pub defer: bool,
    pub views: bool,
    pub multiline: bool,
    pub asyncs: bool,
    pub spawn: bool,
    pub mutex: bool,
    pub two_locks: bool,
    /// `RwLock` and `Atomic` changed by spawned closures, beside `Mutex`.
    pub sync_types: bool,
    /// `select` over receives, timers and async calls, `receive_timeout`, and a blocking
    /// `select` in threads.
    pub select: bool,
    /// Structs with `drop` (and `copy`).
    pub drops: bool,
    /// The program ends with a bug a debug build must stop at.
    pub trap: bool,
    /// `Scorer` has a `take(own self)` method, called on boxes and values.
    pub own_self: bool,
    /// Documentation comments on items, for `uni fmt` to keep.
    pub docs: bool,
    /// `test` blocks, some `@serial` or `@timeout`, which `uni test` runs.
    pub tests: bool,
}

pub const FEATURE_NAMES: &[&str] = &[
    "floats",
    "strings",
    "collections",
    "maps",
    "structs",
    "enums",
    "generics",
    "generic_enum_in_generic",
    "interfaces",
    "results",
    "closures",
    "shared",
    "defer",
    "views",
    "multiline",
    "asyncs",
    "spawn",
    "mutex",
    "two_locks",
    "sync_types",
    "select",
    "drops",
    "trap",
    "own_self",
    "docs",
    "tests",
];

impl Features {
    fn random(rng: &mut Rng) -> Features {
        Features {
            floats: rng.pct(70),
            strings: rng.pct(85),
            collections: rng.pct(85),
            maps: rng.pct(60),
            structs: rng.pct(85),
            enums: rng.pct(80),
            generics: rng.pct(60),
            generic_enum_in_generic: rng.pct(15),
            interfaces: rng.pct(50),
            results: rng.pct(70),
            closures: rng.pct(70),
            shared: rng.pct(40),
            defer: rng.pct(60),
            views: rng.pct(60),
            multiline: rng.pct(30),
            asyncs: rng.pct(30),
            spawn: rng.pct(50),
            mutex: rng.pct(30),
            two_locks: rng.pct(5),
            drops: rng.pct(40),
            trap: rng.pct(8),
            own_self: rng.pct(50),
            docs: rng.pct(40),
            tests: rng.pct(30),
            sync_types: rng.pct(50),
            select: rng.pct(40),
        }
    }

    pub fn set(&mut self, name: &str, on: bool) -> bool {
        let f = match name {
            "floats" => &mut self.floats,
            "strings" => &mut self.strings,
            "collections" => &mut self.collections,
            "maps" => &mut self.maps,
            "structs" => &mut self.structs,
            "enums" => &mut self.enums,
            "generics" => &mut self.generics,
            "generic_enum_in_generic" => &mut self.generic_enum_in_generic,
            "interfaces" => &mut self.interfaces,
            "results" => &mut self.results,
            "closures" => &mut self.closures,
            "shared" => &mut self.shared,
            "defer" => &mut self.defer,
            "views" => &mut self.views,
            "multiline" => &mut self.multiline,
            "asyncs" => &mut self.asyncs,
            "spawn" => &mut self.spawn,
            "mutex" => &mut self.mutex,
            "two_locks" => &mut self.two_locks,
            "sync_types" => &mut self.sync_types,
            "select" => &mut self.select,
            "drops" => &mut self.drops,
            "trap" => &mut self.trap,
            "own_self" => &mut self.own_self,
            "docs" => &mut self.docs,
            "tests" => &mut self.tests,
            _ => return false,
        };
        *f = on;
        true
    }
}

pub struct Options {
    /// Features to turn off whatever the seed says.
    pub without: Vec<String>,
    /// Features to turn on whatever the seed says.
    pub with: Vec<String>,
}

const WORDS: &[&str] = &["ab", "cat", "Dog", "x", "", "hello world", "a,b,c", "  pad  ", "zz9", "Mixed Case", "q-r", "one two", "7", "-12", "3.5", "end."];

pub struct Gen {
    rng: Rng,
    pub feat: Features,
    structs: Vec<SDef>,
    enums: Vec<EDef>,
    fns: Vec<FSig>,
    /// Pure `fn(i64): i64` functions, usable as values.
    pures: Vec<String>,
    /// Higher-order helpers, by kind.
    helpers: BTreeSet<String>,
    f: Fctx,
    out: String,
    ind: usize,
    has_scorer: bool,
    uses_math: bool,
    uses_async: bool,
    uses_time: bool,
    /// Lines of helper functions, written after everything else.
    helper_src: String,
}

const BUDGET: u64 = 40_000;

impl Gen {
    pub fn new(seed: u64, opts: &Options) -> Gen {
        let mut rng = Rng::new(seed);
        let mut feat = Features::random(&mut rng);
        for w in &opts.without {
            feat.set(w, false);
        }
        for w in &opts.with {
            feat.set(w, true);
        }
        if !feat.asyncs {
            feat.spawn = false;
            feat.mutex = false;
            feat.select = false;
        }
        if !feat.mutex {
            feat.two_locks = false;
            feat.sync_types = false;
        }
        Gen {
            rng,
            feat,
            structs: vec![],
            enums: vec![],
            fns: vec![],
            pures: vec![],
            helpers: BTreeSet::new(),
            f: Fctx::default(),
            out: String::new(),
            ind: 0,
            has_scorer: false,
            uses_math: false,
            uses_async: false,
            uses_time: false,
            helper_src: String::new(),
        }
    }

    // ---------- output ----------

    fn line(&mut self, s: &str) {
        for _ in 0..self.ind {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn flush_pending(&mut self) {
        if self.f.auto_freeze {
            self.f.auto_freeze = false;
            let t: Vec<(usize, usize)> = std::mem::take(&mut self.f.touched).into_iter().filter(|&(si, vi)| si < self.f.scopes.len() && vi < self.f.scopes[si].len()).collect();
            for at in &t {
                self.var_mut(*at).frozen += 1;
            }
            self.f.freeze_stack.last_mut().unwrap().extend(t);
        }
        let p = std::mem::take(&mut self.f.pending);
        for l in p {
            self.line(&l);
        }
    }

    // ---------- types ----------

    fn ty_s(&self, t: &Ty) -> String {
        match t {
            Ty::Int(k) => k.name().to_string(),
            Ty::F64 => "f64".into(),
            Ty::F32 => "f32".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "char".into(),
            Ty::Str => "str".into(),
            Ty::String => "String".into(),
            Ty::List(e) => format!("List<{}>", self.ty_s(e)),
            Ty::Map(k, v) => format!("Map<{}, {}>", self.ty_s(k), self.ty_s(v)),
            Ty::Set(e) => format!("Set<{}>", self.ty_s(e)),
            Ty::Arr(e, n) => format!("[{}; {}]", self.ty_s(e), n),
            Ty::Slice(e) => format!("[{}]", self.ty_s(e)),
            Ty::Opt(e) => format!("{}?", self.ty_s(e)),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| self.ty_s(t)).collect::<Vec<_>>().join(", ")),
            Ty::Struct(i) => self.structs[*i].name.clone(),
            Ty::Enum(i) => self.enums[*i].name.clone(),
            Ty::Wrap(e) => format!("Wrap<{}>", self.ty_s(e)),
            Ty::Cell(e) => format!("Cell<{}>", self.ty_s(e)),
            Ty::Boxed(e) => format!("Box<{}>", self.ty_s(e)),
            Ty::Shared(i) => format!("shared mut {}", self.structs[*i].name),
            Ty::Res(e, err) => match err {
                ErrT::Error => format!("Result<{}>", self.ty_s(e)),
                ErrT::Fail => format!("Result<{}, Fail>", self.ty_s(e)),
                ErrT::App => format!("Result<{}, AppErr>", self.ty_s(e)),
            },
            Ty::Func(a, r) => format!("fn({}): {}", self.ty_s(a), self.ty_s(r)),
        }
    }

    /// Copied on assignment: numbers, `bool`, `char`, and structs, enums, tuples and arrays of
    /// them. Conservative: anything else is treated as owned, which is always valid.
    fn is_plain(&self, t: &Ty) -> bool {
        match t {
            Ty::Int(_) | Ty::F64 | Ty::F32 | Ty::Bool | Ty::Char => true,
            Ty::Arr(e, _) => self.is_plain(e),
            Ty::Tuple(ts) => ts.iter().all(|t| self.is_plain(t)),
            Ty::Struct(i) => self.structs[*i].plain,
            Ty::Enum(i) => self.enums[*i].plain,
            _ => false,
        }
    }

    fn is_eq(&self, t: &Ty) -> bool {
        match t {
            Ty::Map(..) | Ty::Set(..) | Ty::Func(..) | Ty::Res(..) | Ty::Shared(_) => false,
            Ty::List(e) | Ty::Arr(e, _) | Ty::Opt(e) | Ty::Wrap(e) | Ty::Cell(e) | Ty::Boxed(e) | Ty::Slice(e) => self.is_eq(e),
            Ty::Tuple(ts) => ts.iter().all(|t| self.is_eq(t)),
            Ty::Struct(i) => self.structs[*i].fields.iter().all(|f| self.is_eq(&f.ty)),
            Ty::Enum(i) => self.enums[*i].variants.iter().all(|v| v.1.iter().all(|f| self.is_eq(&f.1))),
            _ => true,
        }
    }

    fn has_float(&self, t: &Ty) -> bool {
        match t {
            Ty::F64 | Ty::F32 => true,
            Ty::List(e) | Ty::Arr(e, _) | Ty::Opt(e) | Ty::Wrap(e) | Ty::Cell(e) | Ty::Boxed(e) | Ty::Slice(e) | Ty::Set(e) => self.has_float(e),
            Ty::Map(k, v) => self.has_float(k) || self.has_float(v),
            Ty::Tuple(ts) => ts.iter().any(|t| self.has_float(t)),
            Ty::Struct(i) => self.structs[*i].fields.iter().any(|f| self.has_float(&f.ty)),
            Ty::Enum(i) => self.enums[*i].variants.iter().any(|v| v.1.iter().any(|f| self.has_float(&f.1))),
            _ => false,
        }
    }

    fn int_kind(&mut self) -> IntK {
        if self.rng.pct(35) {
            IntK::I64
        } else {
            *self.rng.pick(&INTS)
        }
    }

    fn scalar_ty(&mut self) -> Ty {
        match self.rng.weighted(&[10, 3, if self.feat.floats { 3 } else { 0 }, 1, if self.feat.strings { 4 } else { 0 }]) {
            0 => Ty::Int(self.int_kind()),
            1 => Ty::Bool,
            2 => {
                if self.rng.pct(75) {
                    Ty::F64
                } else {
                    Ty::F32
                }
            }
            3 => Ty::Char,
            _ => Ty::String,
        }
    }

    /// A type for a variable, parameter, field or return value.
    fn rand_ty(&mut self, depth: u32) -> Ty {
        let f = self.feat.clone();
        let w = [
            30,
            if f.collections { 8 } else { 0 },
            if f.maps { 3 } else { 0 },
            if f.maps { 2 } else { 0 },
            if f.collections { 3 } else { 0 },
            4,
            3,
            if f.structs && !self.structs.is_empty() { 8 } else { 0 },
            if f.enums && !self.enums.is_empty() { 6 } else { 0 },
            if f.generics { 3 } else { 0 },
            if f.generics { 2 } else { 0 },
            if f.structs && !self.structs.is_empty() { 1 } else { 0 },
            if f.shared && !self.structs.is_empty() { 2 } else { 0 },
        ];
        if depth == 0 {
            return self.scalar_ty();
        }
        match self.rng.weighted(&w) {
            0 => self.scalar_ty(),
            1 => {
                let e = self.elem_ty(depth - 1);
                Ty::List(Box::new(e))
            }
            2 => {
                let k = if self.rng.pct(60) && f.strings { Ty::String } else { Ty::Int(*self.rng.pick(&[IntK::I64, IntK::I32, IntK::U8])) };
                let v = self.elem_ty(depth - 1);
                Ty::Map(Box::new(k), Box::new(v))
            }
            3 => {
                let k = if self.rng.pct(50) && f.strings { Ty::String } else { Ty::Int(*self.rng.pick(&[IntK::I64, IntK::U16])) };
                Ty::Set(Box::new(k))
            }
            4 => {
                let e = Ty::Int(self.int_kind());
                Ty::Arr(Box::new(e), self.rng.range(1, 4) as usize)
            }
            5 => {
                let e = self.elem_ty(depth - 1);
                match e {
                    Ty::Opt(_) => e,
                    e => Ty::Opt(Box::new(e)),
                }
            }
            6 => {
                let a = self.scalar_ty();
                let b = self.scalar_ty();
                Ty::Tuple(vec![a, b])
            }
            7 => Ty::Struct(self.rng.below(self.structs.len() as u64) as usize),
            8 => Ty::Enum(self.rng.below(self.enums.len() as u64) as usize),
            9 => {
                let e = self.elem_ty(depth - 1);
                Ty::Wrap(Box::new(e))
            }
            10 => {
                let e = self.elem_ty(depth - 1);
                Ty::Cell(Box::new(e))
            }
            11 => Ty::Boxed(Box::new(Ty::Struct(self.rng.below(self.structs.len() as u64) as usize))),
            _ => Ty::Shared(self.rng.below(self.structs.len() as u64) as usize),
        }
    }

    fn elem_ty(&mut self, depth: u32) -> Ty {
        if depth > 0 && self.rng.pct(25) {
            if self.feat.structs && !self.structs.is_empty() && self.rng.pct(50) {
                return Ty::Struct(self.rng.below(self.structs.len() as u64) as usize);
            }
            let s = self.scalar_ty();
            return Ty::Opt(Box::new(s));
        }
        self.scalar_ty()
    }

    // ---------- names and scopes ----------

    fn fresh(&mut self, prefix: &str) -> String {
        self.f.counter += 1;
        format!("{}{}", prefix, self.f.counter)
    }

    fn declare(&mut self, name: &str, ty: Ty, kind: VK) {
        let v = Var { name: name.to_string(), ty, kind, moved: false, frozen: 0, excluded: false, loop_depth: self.f.loops };
        self.f.scopes.last_mut().unwrap().push(v);
    }

    fn push_scope(&mut self) {
        self.f.scopes.push(vec![]);
    }

    fn pop_scope(&mut self) {
        self.f.scopes.pop();
    }

    /// The barrier between scope `si` and the code being generated, if any: the innermost
    /// closure that captures it.
    fn barrier_for(&self, si: usize) -> Option<Barrier> {
        let mut found: Option<Barrier> = None;
        for b in &self.f.barriers {
            if si < b.scope {
                match found {
                    None => found = Some(*b),
                    Some(f) => {
                        // Any owned closure on the way makes the capture owned.
                        found = Some(Barrier { scope: b.scope, owned: f.owned || b.owned, may_change: f.may_change && b.may_change });
                    }
                }
            }
        }
        found
    }

    /// Variables that may be read here, as (scope, index).
    fn readable(&self) -> Vec<(usize, usize)> {
        let mut out = vec![];
        for (si, s) in self.f.scopes.iter().enumerate() {
            for (vi, v) in s.iter().enumerate() {
                if v.moved || v.excluded || v.name == "t" {
                    continue;
                }
                if let Some(b) = self.barrier_for(si) {
                    if b.owned && !self.is_plain(&v.ty) {
                        continue;
                    }
                }
                out.push((si, vi));
            }
        }
        out
    }

    fn var(&self, at: (usize, usize)) -> &Var {
        &self.f.scopes[at.0][at.1]
    }

    fn var_mut(&mut self, at: (usize, usize)) -> &mut Var {
        &mut self.f.scopes[at.0][at.1]
    }

    fn find_var(&self, name: &str) -> Option<(usize, usize)> {
        for (si, s) in self.f.scopes.iter().enumerate() {
            for (vi, v) in s.iter().enumerate() {
                if v.name == name {
                    return Some((si, vi));
                }
            }
        }
        None
    }

    fn can_change(&self, at: (usize, usize)) -> bool {
        let v = self.var(at);
        if v.moved || v.excluded || v.frozen > 0 || v.name == "t" {
            return false;
        }
        if let Some(b) = self.barrier_for(at.0) {
            if b.owned || !b.may_change {
                return false;
            }
        }
        match v.kind {
            VK::Var | VK::MutParam => true,
            _ => false,
        }
    }

    /// Whether a statement may move the variable, whatever the expression being made allows.
    fn can_move_now(&self, at: (usize, usize)) -> bool {
        let v = self.var(at);
        !v.moved && !v.excluded && v.frozen == 0 && matches!(v.kind, VK::Var | VK::Const) && v.loop_depth == self.f.loops && self.barrier_for(at.0).is_none()
    }

    fn can_move(&self, at: (usize, usize)) -> bool {
        let v = self.var(at);
        self.f.may_move > 0
            && !v.moved
            && !v.excluded
            && v.frozen == 0
            && matches!(v.kind, VK::Var | VK::Const)
            && v.loop_depth == self.f.loops
            && self.barrier_for(at.0).is_none()
            && v.name != "t"
            && !self.f.lent.contains(&at)
    }

    /// Variables whose value may be changed, with the given type.
    fn changeable(&self, pred: &dyn Fn(&Ty) -> bool) -> Vec<(usize, usize)> {
        let mut out = vec![];
        for (si, s) in self.f.scopes.iter().enumerate() {
            for vi in 0..s.len() {
                if self.can_change((si, vi)) && pred(&s[vi].ty) {
                    out.push((si, vi));
                }
            }
        }
        out
    }

    // ---------- places ----------

    /// Places of type `ty` that can be read: variables and fields of variables. Each is
    /// (text, variable, whether it is the variable itself).
    fn places(&self, ty: &Ty) -> Vec<(String, (usize, usize), bool)> {
        let mut out = vec![];
        for at in self.readable() {
            let v = self.var(at);
            let name = v.name.clone();
            let vt = v.ty.clone();
            if &vt == ty {
                out.push((name.clone(), at, true));
            }
            self.sub_places(&name, &vt, ty, at, &mut out, 2);
        }
        out
    }

    fn sub_places(&self, path: &str, vt: &Ty, ty: &Ty, at: (usize, usize), out: &mut Vec<(String, (usize, usize), bool)>, depth: u32) {
        if depth == 0 {
            return;
        }
        let fields: Vec<(String, Ty)> = match vt {
            Ty::Struct(i) | Ty::Shared(i) => self.structs[*i].fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect(),
            Ty::Boxed(inner) => match &**inner {
                Ty::Struct(i) => self.structs[*i].fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect(),
                _ => vec![],
            },
            Ty::Tuple(ts) => ts.iter().enumerate().map(|(i, t)| (i.to_string(), t.clone())).collect(),
            Ty::Cell(e) => vec![("v".to_string(), (**e).clone()), ("n".to_string(), i64t())],
            _ => vec![],
        };
        for (fname, ft) in fields {
            let p = format!("{}.{}", path, fname);
            if &ft == ty {
                out.push((p.clone(), at, false));
            }
            self.sub_places(&p, &ft, ty, at, out, depth - 1);
        }
    }

    /// A place of type `ty` as a value in an owned position: copied, or the variable moved.
    fn place_value(&mut self, ty: &Ty, own: bool) -> Option<String> {
        let ps = self.places(ty);
        if ps.is_empty() {
            return None;
        }
        let (text, at, bare) = self.rng.pick(&ps).clone();
        self.f.touched.push(at);
        if !own || self.is_plain(ty) || matches!(ty, Ty::Shared(_)) {
            if !self.is_plain(ty) {
                self.f.lent.push(at);
            }
            return Some(text);
        }
        if matches!(ty, Ty::Func(..)) {
            return None;
        }
        if bare && self.can_move(at) && self.rng.pct(20) {
            self.var_mut(at).moved = true;
            return Some(text);
        }
        // `.copy()` of a box gives a new box.
        Some(format!("{}.copy()", text))
    }

    // ---------- literals ----------

    fn int_lit(&mut self, k: IntK) -> String {
        let v: i128 = match self.rng.below(12) {
            0 => 0,
            1 => 1,
            2 => k.max(),
            3 => k.min(),
            4 => k.max() - 1,
            5 => {
                if k.signed() {
                    -1
                } else {
                    2
                }
            }
            6 | 7 | 8 => {
                let lo = if k.signed() { -20 } else { 0 };
                self.rng.range(lo, 20) as i128
            }
            9 => (1i128 << self.rng.below(k.bits() as u64 - 1)) as i128,
            _ => {
                let r = self.rng.next() as i128;
                let span = k.max() - k.min() + 1;
                k.min() + r.rem_euclid(span)
            }
        };
        let v = v.clamp(k.min(), k.max());
        if v < 0 {
            format!("({})", v)
        } else if self.rng.pct(5) && v > 9 {
            format!("0x{:X}", v)
        } else if self.rng.pct(3) && v > 1000 {
            // Digit separators.
            let s = v.to_string();
            let mut o = String::new();
            for (i, c) in s.chars().enumerate() {
                if i > 0 && (s.len() - i) % 3 == 0 {
                    o.push('_');
                }
                o.push(c);
            }
            o
        } else {
            v.to_string()
        }
    }

    fn float_lit(&mut self) -> String {
        let s = match self.rng.below(10) {
            0 => "0.0".to_string(),
            1 => "1.0".to_string(),
            2 => "-2.5".to_string(),
            3 => "0.1".to_string(),
            4 => "1e10".to_string(),
            5 => "3.25e-5".to_string(),
            6 => format!("{}.{}", self.rng.range(0, 999), self.rng.range(0, 99)),
            7 => "-0.0".to_string(),
            8 => "123456.789".to_string(),
            _ => format!("{}.5", self.rng.range(-50, 50)),
        };
        if s.starts_with('-') {
            format!("({})", s)
        } else {
            s
        }
    }

    fn char_lit(&mut self) -> String {
        self.rng.pick(&["'a'", "'Z'", "'0'", "' '", "'é'", "'\\n'", "'\\t'", "'\\''", "'λ'", "'\\\\'", "'{'", "'q'"]).to_string()
    }

    fn ascii_char_lit(&mut self) -> String {
        self.rng.pick(&["'a'", "'Z'", "'0'", "' '", "'-'", "'q'", "','"]).to_string()
    }

    fn str_lit(&mut self) -> String {
        let w = self.rng.pick(WORDS).to_string();
        let mut s = String::from("\"");
        s.push_str(&w);
        if self.rng.pct(10) {
            s.push_str(self.rng.pick(&["\\n", "\\t", "\\\"", "\\\\", "\\{x\\}"]));
        }
        s.push('"');
        s
    }

    fn lit(&mut self, ty: &Ty) -> String {
        match ty {
            Ty::Int(k) => self.int_lit(*k),
            Ty::F64 | Ty::F32 => self.float_lit(),
            Ty::Bool => if self.rng.pct(50) { "true" } else { "false" }.to_string(),
            Ty::Char => self.char_lit(),
            Ty::Str | Ty::String => self.str_lit(),
            Ty::List(e) => {
                let n = self.rng.below(4);
                if n == 0 {
                    return format!("List<{}>.new()", self.ty_s(e));
                }
                let items: Vec<String> = (0..n).map(|_| self.lit(e)).collect();
                format!("[{}]", items.join(", "))
            }
            Ty::Slice(e) => {
                let n = self.rng.range(1, 3);
                let items: Vec<String> = (0..n).map(|_| self.lit(e)).collect();
                format!("[{}]", items.join(", "))
            }
            Ty::Arr(e, n) => {
                let items: Vec<String> = (0..*n).map(|_| self.lit(e)).collect();
                format!("[{}]", items.join(", "))
            }
            Ty::Map(k, v) => {
                let n = self.rng.below(3);
                if n == 0 {
                    return format!("Map<{}, {}>.new()", self.ty_s(k), self.ty_s(v));
                }
                let keys = self.distinct_keys(k, n as usize);
                let mut items = vec![];
                for key in keys {
                    let val = self.lit(v);
                    items.push(format!("{}: {}", key, val));
                }
                format!("Map<{}, {}> {{ {} }}", self.ty_s(k), self.ty_s(v), items.join(", "))
            }
            Ty::Set(e) => {
                let n = self.rng.below(3);
                if n == 0 {
                    return format!("Set<{}>.new()", self.ty_s(e));
                }
                let keys = self.distinct_keys(e, n as usize);
                format!("Set<{}> {{ {} }}", self.ty_s(e), keys.join(", "))
            }
            Ty::Opt(e) => {
                if self.rng.pct(40) {
                    "None".to_string()
                } else if self.rng.pct(50) {
                    let x = self.lit(e);
                    format!("Some({})", x)
                } else {
                    self.lit(e)
                }
            }
            Ty::Tuple(ts) => {
                let items: Vec<String> = ts.iter().map(|t| self.lit(t)).collect();
                format!("({})", items.join(", "))
            }
            Ty::Struct(i) => self.struct_lit(*i, 0),
            Ty::Enum(i) => self.enum_lit(*i, 0),
            Ty::Wrap(e) => {
                if self.rng.pct(40) {
                    format!("Wrap<{}>.Nothing", self.ty_s(e))
                } else {
                    let x = self.lit(e);
                    format!("Wrap<{}>.Val({})", self.ty_s(e), x)
                }
            }
            Ty::Cell(e) => {
                let x = self.lit(e);
                format!("Cell<{}> {{ v: {}, n: {} }}", self.ty_s(e), x, self.rng.range(0, 9))
            }
            Ty::Boxed(e) => {
                let x = self.lit(e);
                format!("Box.new({})", x)
            }
            Ty::Shared(i) => {
                let x = self.struct_lit(*i, 0);
                format!("shared mut {}", x)
            }
            Ty::Res(e, _) => self.lit(e),
            Ty::Func(a, r) => {
                let p = self.fresh("c");
                let body = self.lit(r);
                format!("({}: {}) => {}", p, self.ty_s(a), body)
            }
        }
    }

    fn distinct_keys(&mut self, k: &Ty, n: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        for i in 0..n * 3 {
            if out.len() == n {
                break;
            }
            let key = match k {
                Ty::String => format!("\"k{}\"", self.rng.below(6)),
                Ty::Int(_) => format!("{}", (self.rng.below(50) + i as u64) % 100),
                _ => self.lit(k),
            };
            if seen.insert(key.clone()) {
                out.push(key);
            }
        }
        out
    }

    fn struct_lit(&mut self, i: usize, d: u32) -> String {
        let s = self.structs[i].clone();
        let mut parts = vec![];
        for f in &s.fields {
            if f.default.is_some() && self.rng.pct(50) {
                continue;
            }
            let v = if d > 0 { self.ex(&f.ty, d - 1) } else { self.lit(&f.ty) };
            parts.push(format!("{}: {}", f.name, v));
        }
        if parts.is_empty() {
            format!("{} {{}}", s.name)
        } else {
            format!("{} {{ {} }}", s.name, parts.join(", "))
        }
    }

    fn enum_lit(&mut self, i: usize, d: u32) -> String {
        let e = self.enums[i].clone();
        let (vn, fields) = self.rng.pick(&e.variants).clone();
        if fields.is_empty() {
            return format!("{}.{}", e.name, vn);
        }
        let args: Vec<String> = fields.iter().map(|(_, t)| if d > 0 { self.ex(t, d - 1) } else { self.lit(t) }).collect();
        format!("{}.{}({})", e.name, vn, args.join(", "))
    }

    // ---------- helpers emitted on demand ----------

    fn need(&mut self, name: &str) -> String {
        if self.helpers.insert(name.to_string()) {
            let src = self.helper_def(name);
            self.helper_src.push_str(&src);
            self.helper_src.push('\n');
        }
        name.to_string()
    }

    fn helper_def(&mut self, name: &str) -> String {
        let parts: Vec<&str> = name.split('_').collect();
        let kind = |s: &str| INTS.iter().copied().find(|k| k.name() == s).unwrap();
        match parts[0] {
            "add" | "sub" | "mul" | "div" | "rem" => {
                let k = kind(parts[1]);
                let t = k.name();
                let (min, max) = (k.min(), k.max());
                let body = match parts[0] {
                    "add" => {
                        if k.signed() {
                            format!("if (b > 0 && a > {max} - b) || (b < 0 && a < {} - b) {{\n        return a\n    }}\n    return a + b", lit_text(min))
                        } else {
                            format!("if a > {max} - b {{\n        return a\n    }}\n    return a + b")
                        }
                    }
                    "sub" => {
                        if k.signed() {
                            format!("if (b < 0 && a > {max} + b) || (b > 0 && a < {} + b) {{\n        return a\n    }}\n    return a - b", lit_text(min))
                        } else {
                            "if a < b {\n        return b - a\n    }\n    return a - b".to_string()
                        }
                    }
                    "mul" => {
                        if k.bits() < 64 {
                            let wide = if k.signed() { "i64" } else { "u64" };
                            format!("const w = (a as {wide}) * (b as {wide})\n    if w > {max} || w < {} {{\n        return a ^ b\n    }}\n    return w as {t}", lit_text(min))
                        } else if k.signed() {
                            "if a > -3037000499 && a < 3037000499 && b > -3037000499 && b < 3037000499 {\n        return a * b\n    }\n    return a ^ b".to_string()
                        } else {
                            "if a != 0 && b > 18446744073709551615 / a {\n        return a ^ b\n    }\n    return a * b".to_string()
                        }
                    }
                    "div" => {
                        if k.signed() {
                            format!("if b == 0 || (a == {} && b == -1) {{\n        return a\n    }}\n    return a / b", lit_text(min))
                        } else {
                            "if b == 0 {\n        return a\n    }\n    return a / b".to_string()
                        }
                    }
                    _ => {
                        if k.signed() {
                            "if b == 0 || b == -1 {\n        return a\n    }\n    return a % b".to_string()
                        } else {
                            "if b == 0 {\n        return a\n    }\n    return a % b".to_string()
                        }
                    }
                };
                format!("fn {name}(a: {t}, b: {t}): {t} {{\n    {body}\n}}\n")
            }
            "cv" => {
                // cv_FROM_TO: a guarded conversion.
                let (f, to) = (kind(parts[1]), kind(parts[2]));
                let mut conds = vec![];
                if to.min() > f.min() {
                    conds.push(format!("x >= {}", lit_text(to.min())));
                }
                if to.max() < f.max() {
                    conds.push(format!("x <= {}", to.max()));
                }
                let fallback = if to.signed() { "-7" } else { "7" };
                format!(
                    "fn {name}(x: {}): {} {{\n    if {} {{\n        return x as {}\n    }}\n    return {}\n}}\n",
                    f.name(),
                    to.name(),
                    conds.join(" && "),
                    to.name(),
                    fallback
                )
            }
            "fcv" => {
                // fcv_F_TO: a float to an integer.
                let to = kind(parts[2]);
                let lim = if to.bits() == 8 { "100.0" } else { "30000.0" };
                let lo = if to.signed() { format!("-{}", lim) } else { "0.0".to_string() };
                format!(
                    "fn {name}(x: {}): {} {{\n    if x > {} && x < {} {{\n        return x as {}\n    }}\n    return 3\n}}\n",
                    parts[1],
                    to.name(),
                    lo,
                    lim,
                    to.name()
                )
            }
            "hu" => {
                // hu_K: an integer's bits as a u64, for the trace.
                let k = kind(parts[1]);
                if k.signed() {
                    format!(
                        "fn {name}(x: {}): u64 {{\n    if x >= 0 {{\n        return x as u64\n    }}\n    return ((-(x + 1)) as u64) ^ 9223372036854775808\n}}\n",
                        k.name()
                    )
                } else {
                    format!("fn {name}(x: {}): u64 {{\n    return x as u64\n}}\n", k.name())
                }
            }
            "hs" => "fn hs(s: str): u64 {\n    var h: u64 = 1469598103934665603\n    for b in s.bytes() {\n        h = (h ^ (b as u64)) *% 1099511628211\n    }\n    return h\n}\n".to_string(),
            "idx" => "fn idx(i: i64, n: i64): i64 {\n    if n <= 0 {\n        return 0\n    }\n    const r = i % n\n    if r < 0 {\n        return r + n\n    }\n    return r\n}\n".to_string(),
            "rep" => "fn rep(n: i64, body: fn()) {\n    for _ in 0..n {\n        body()\n    }\n}\n".to_string(),
            "apply" => "fn apply(f: fn(i64): i64, x: i64): i64 {\n    return f(f(x))\n}\n".to_string(),
            "fold" => "fn fold(xs: [i64], f: fn(i64, i64): i64): i64 {\n    var acc: i64 = 0\n    for x in xs {\n        acc = f(acc, x)\n    }\n    return acc\n}\n".to_string(),
            "pick" => "fn pick<T>(c: bool, own a: T, own b: T): T {\n    if c {\n        return a\n    }\n    return b\n}\n".to_string(),
            "firstor" => "fn firstor<T>(xs: [T], d: T): T {\n    if xs.len > 0 {\n        return xs[0].copy()\n    }\n    return d.copy()\n}\n".to_string(),
            "bigger" => "fn bigger<T: Ord>(a: T, b: T): T {\n    if a < b {\n        return b.copy()\n    }\n    return a.copy()\n}\n".to_string(),
            "countif" => "fn countif<T>(xs: [T], keep: fn(T): bool): i64 {\n    var n = 0\n    for x in xs {\n        if keep(x) {\n            n += 1\n        }\n    }\n    return n\n}\n".to_string(),
            "wrapval" => "fn wrapval<T>(own x: T): Wrap<T> {\n    return Wrap.Val(x)\n}\n".to_string(),
            "wrapnone" => "fn wrapnone<T>(own x: T, c: bool): Wrap<T> {\n    if c {\n        return Wrap<T>.Nothing\n    }\n    return Wrap<T>.Val(x)\n}\n".to_string(),
            "typed" => "fn typed<T>(own x: T): T {\n    return x\n}\n".to_string(),
            "ident" => "@noinline\nfn ident(x: i64): i64 {\n    return x\n}\n".to_string(),
            "cellof" => "fn cellof<T>(own x: T, n: i64): Cell<T> {\n    return Cell<T> { v: x, n: n }\n}\n".to_string(),
            "mkadd" => "fn mkadd(k: i64): fn(i64): i64 {\n    return (x) => x +% k\n}\n".to_string(),
            "scoreall" => "fn scoreall<T: Scorer>(xs: [T]): i64 {\n    var s: i64 = 0\n    for x in xs {\n        s = s +% x.score()\n    }\n    return s\n}\n".to_string(),
            "dynscore" => "fn dynscore(xs: [Box<any Scorer>]): i64 {\n    var s: i64 = 0\n    for x in xs {\n        s = s +% x.score()\n    }\n    return s\n}\n".to_string(),
            _ => panic!("unknown helper {}", name),
        }
    }

    fn hash_of(&mut self, ty: &Ty, e: &str) -> String {
        match ty {
            Ty::Int(k) => {
                let h = self.need(&format!("hu_{}", k.name()));
                format!("{}({})", h, e)
            }
            Ty::Bool => format!("(if {} {{ 3 }} else {{ 5 }})", e),
            Ty::Char => format!("(({}) as u64)", e),
            Ty::Str | Ty::String => {
                self.need("hs");
                format!("hs({})", e)
            }
            _ => {
                self.need("hs");
                format!("hs(\"{{{}}}\")", e)
            }
        }
    }

    // ---------- expressions ----------

    /// An expression of type `ty` in an owned position.
    fn ex(&mut self, ty: &Ty, d: u32) -> String {
        self.gen(ty, d, true)
    }

    /// An expression of type `ty` that is only read.
    fn bx(&mut self, ty: &Ty, d: u32) -> String {
        self.gen(ty, d, false)
    }

    fn gen(&mut self, ty: &Ty, d: u32, own: bool) -> String {
        if d == 0 || self.rng.pct(20) {
            if self.rng.pct(65) {
                if let Some(p) = self.place_value(ty, own) {
                    return p;
                }
            }
            if matches!(ty, Ty::Str) && !own && self.rng.pct(50) {
                if let Some(p) = self.place_value(&Ty::String, false) {
                    return p;
                }
            }
            if let (Ty::Slice(e), false) = (ty, own) {
                if self.rng.pct(60) {
                    let l = Ty::List(e.clone());
                    if let Some(p) = self.place_value(&l, false) {
                        return p;
                    }
                }
            }
            return self.lit(ty);
        }
        for _ in 0..4 {
            if let Some(e) = self.compound(ty, d, own) {
                return e;
            }
        }
        self.place_value(ty, own).unwrap_or_else(|| self.lit(ty))
    }

    /// An expression read where nothing gives it a type (a receiver, `print`, `==`): a literal
    /// that needs one (`None`, `[1, 2]` of `u8`) is given its type with `typed<T>(...)`.
    fn rx(&mut self, ty: &Ty, d: u32) -> String {
        if !self.needs_context(ty) {
            return self.bx(ty, d);
        }
        if self.rng.pct(60) {
            if let Some(p) = self.place_value(ty, false) {
                return p;
            }
        }
        self.need("typed");
        // A view type is made as its owner: a `[T]` as a `List<T>`.
        let ty = match ty {
            Ty::Slice(e) => Ty::List(e.clone()),
            t => t.clone(),
        };
        let e = self.ex(&ty, d);
        format!("typed<{}>({})", self.ty_s(&ty), e)
    }

    fn needs_context(&self, t: &Ty) -> bool {
        match t {
            Ty::Opt(_) | Ty::List(_) => true,
            Ty::Int(k) => *k != IntK::I64,
            Ty::F32 => true,
            Ty::Arr(e, _) | Ty::Slice(e) => !matches!(**e, Ty::Int(IntK::I64) | Ty::String | Ty::F64 | Ty::Bool) || self.needs_context(e),
            Ty::Tuple(ts) => ts.iter().any(|t| self.needs_context(t)),
            _ => false,
        }
    }

    /// Explicit type arguments for a generic call, or none when the arguments' default types
    /// already give them.
    fn targs(&mut self, t: &Ty) -> String {
        let default = matches!(t, Ty::Int(IntK::I64) | Ty::F64 | Ty::Bool | Ty::Char);
        if default && self.rng.pct(50) {
            String::new()
        } else {
            format!("<{}>", self.ty_s(t))
        }
    }

    fn cond(&mut self, d: u32) -> String {
        self.bx(&Ty::Bool, d)
    }

    fn compound(&mut self, ty: &Ty, d: u32, own: bool) -> Option<String> {
        let d1 = d - 1;
        // Choices that work for every type.
        match self.rng.below(14) {
            0 => {
                // A branch's value is the `if`'s: places in it are copied, or moved.
                let c = self.cond(d1);
                let a = self.gen(ty, d1, true);
                let b = self.gen(ty, d1, true);
                return Some(format!("(if {} {{ {} }} else {{ {} }})", c, a, b));
            }
            1 => return self.call_returning(ty, d1),
            2 if self.feat.enums && !self.enums.is_empty() => return self.match_expr(ty, d1, own),
            3 => return self.int_match_expr(ty, d1, own),
            _ => {}
        }
        match ty {
            Ty::Int(k) => Some(self.int_expr(*k, d1)),
            Ty::F64 | Ty::F32 => Some(self.float_expr(ty, d1)),
            Ty::Bool => Some(self.bool_expr(d1)),
            Ty::Char => Some(self.char_expr(d1)),
            Ty::String => self.string_expr(d1),
            Ty::Str => Some(self.str_expr(d1)),
            Ty::List(e) => self.list_expr(e, d1, own),
            Ty::Opt(e) => self.opt_expr(e, d1, own),
            Ty::Struct(i) => {
                if self.rng.pct(70) {
                    Some(self.struct_lit(*i, d1))
                } else {
                    None
                }
            }
            Ty::Enum(i) => Some(self.enum_lit(*i, d1)),
            Ty::Wrap(e) => {
                let e = (**e).clone();
                Some(match self.rng.below(4) {
                    0 => format!("Wrap<{}>.Nothing", self.ty_s(&e)),
                    1 if self.feat.generics => {
                        self.need("wrapval");
                        let x = self.ex(&e, d1);
                        let ta = self.targs(&e);
                        format!("wrapval{}({})", ta, x)
                    }
                    1 if self.feat.generic_enum_in_generic => {
                        self.need("wrapnone");
                        let x = self.ex(&e, d1);
                        let c = self.cond(d1);
                        let ta = self.targs(&e);
                        format!("wrapnone{}({}, {})", ta, x, c)
                    }
                    2 => {
                        let a = self.ex(&e, d1);
                        let b = self.ex(&e, d1);
                        format!("Wrap<{}>.Two({}, {})", self.ty_s(&e), a, b)
                    }
                    _ => {
                        let x = self.ex(&e, d1);
                        format!("Wrap<{}>.Val({})", self.ty_s(&e), x)
                    }
                })
            }
            Ty::Cell(e) => {
                let e = (**e).clone();
                let x = self.ex(&e, d1);
                let n = self.ex(&i64t(), d1);
                if self.feat.generics && self.rng.pct(50) {
                    self.need("cellof");
                    let ta = self.targs(&e);
                    Some(format!("cellof{}({}, {})", ta, x, n))
                } else {
                    Some(format!("Cell<{}> {{ v: {}, n: {} }}", self.ty_s(&e), x, n))
                }
            }
            Ty::Boxed(e) => {
                let x = self.ex(e, d1);
                Some(format!("Box.new({})", x))
            }
            Ty::Tuple(ts) => {
                // A tuple is a new value: what it is made of is copied or moved into it.
                let items: Vec<String> = ts.clone().iter().map(|t| self.gen(t, d1, true)).collect();
                Some(format!("({})", items.join(", ")))
            }
            Ty::Shared(i) => {
                let x = self.struct_lit(*i, d1);
                Some(format!("shared mut {}", x))
            }
            Ty::Map(..) | Ty::Set(..) | Ty::Arr(..) | Ty::Slice(..) => None,
            Ty::Res(..) | Ty::Func(..) => None,
        }
    }

    fn int_expr(&mut self, k: IntK, d: u32) -> String {
        let t = Ty::Int(k);
        let bits = k.bits();
        match self.rng.below(22) {
            0 | 1 => {
                let op = *self.rng.pick(&["+%", "-%", "*%"]);
                let a = self.bx(&t, d);
                let b = self.bx(&t, d);
                // An operand in a box stands for its value; `.*` is the value itself.
                if k == IntK::I64 && self.rng.pct(15) {
                    return match self.rng.below(3) {
                        0 => format!("(Box.new({}) {} {})", a, op, b),
                        1 => format!("({} {} Box.new({}))", a, op, b),
                        _ => format!("(Box.new({}).* {} {})", a, op, b),
                    };
                }
                format!("({} {} {})", a, op, b)
            }
            2 => {
                let op = *self.rng.pick(&["&", "|", "^"]);
                let a = self.bx(&t, d);
                let b = self.bx(&t, d);
                format!("({} {} {})", a, op, b)
            }
            3 => {
                let a = self.bx(&t, d);
                format!("(~{})", a)
            }
            4 => {
                let op = *self.rng.pick(&["<<", ">>"]);
                let a = self.bx(&t, d);
                let b = self.bx(&t, d);
                format!("({} {} ({} & {}))", a, op, b, bits - 1)
            }
            5 | 6 => {
                let op = *self.rng.pick(&["add", "sub", "mul", "div", "rem"]);
                let h = self.need(&format!("{}_{}", op, k.name()));
                let a = self.bx(&t, d);
                let b = self.bx(&t, d);
                format!("{}({}, {})", h, a, b)
            }
            7 | 8 => {
                // Plain operators on operands that cannot overflow.
                let m = k.mul_mask();
                let a = self.bx(&t, d);
                let b = self.bx(&t, d);
                match self.rng.below(4) {
                    0 => format!("(({} & {}) + ({} & {}))", a, m, b, m),
                    1 => format!("(({} & {}) * ({} & {}))", a, m, b, m),
                    2 if k.signed() => format!("(({} & {}) - ({} & {}))", a, m, b, m),
                    2 => format!("(({} | {}) - ({} & {}))", a, m + 1, b, m),
                    _ if k.signed() => format!("(-({} & {}))", a, m),
                    _ => format!("(({} & {}) / (({} & {}) + 1))", a, m, b, m),
                }
            }
            9 | 10 => {
                // From another integer type.
                let f = *self.rng.pick(&INTS);
                let x = self.rx(&Ty::Int(f), d);
                if f == k {
                    x
                } else if f.min() >= k.min() && f.max() <= k.max() {
                    format!("({} as {})", x, k.name())
                } else if self.rng.pct(30) && !k.signed() || (k.signed() && k.bits() > 8 && self.rng.pct(30)) {
                    let mask = if k.signed() { k.max() } else { k.max().min(f.max()) };
                    let mask = mask.min(f.max());
                    format!("(({} & {}) as {})", x, mask, k.name())
                } else {
                    let h = self.need(&format!("cv_{}_{}", f.name(), k.name()));
                    format!("{}({})", h, x)
                }
            }
            11 if self.feat.floats => {
                let ft = if self.rng.pct(70) { "f64" } else { "f32" };
                let x = self.bx(&if ft == "f64" { Ty::F64 } else { Ty::F32 }, d);
                let h = self.need(&format!("fcv_{}_{}", ft, k.name()));
                format!("{}({})", h, x)
            }
            12 => {
                let c = self.bx(&Ty::Char, d);
                if k.bits() >= 32 {
                    format!("({} as {})", c, k.name())
                } else {
                    format!("((({} as u32) & {}) as {})", c, k.max().min(255), k.name())
                }
            }
            13 => {
                let c = self.cond(d);
                format!("(if {} {{ 1 }} else {{ 0 }})", c)
            }
            14 | 15 if k == IntK::I64 => self.len_expr(d),
            16 => {
                let o = Ty::Opt(Box::new(t.clone()));
                let x = self.rx(&o, d);
                let dflt = self.bx(&t, d);
                format!("({} ?? {})", x, dflt)
            }
            17 => self.index_expr(&t, d).unwrap_or_else(|| self.lit(&t)),
            18 if k == IntK::I64 => self.method_int(d).unwrap_or_else(|| self.lit(&t)),
            19 if k == IntK::I64 && self.feat.closures => self.closure_int(d),
            20 if k == IntK::I64 && self.feat.collections => self.iter_int(d),
            15 if !self.f.no_methods && self.rng.pct(30) => {
                let n = self.bx(&i64t(), d);
                let acc = self.bx(&i64t(), d);
                let r = format!("rec(({}) & 7, {})", n, acc);
                if k == IntK::I64 {
                    r
                } else {
                    format!("((({}) & {}) as {})", r, k.max().min(i64::MAX as i128), k.name())
                }
            }
            21 if self.feat.generics => {
                if self.rng.pct(50) {
                    self.need("bigger");
                    let a = self.bx(&t, d);
                    let b = self.bx(&t, d);
                    let ta = self.targs(&t);
                    format!("bigger{}({}, {})", ta, a, b)
                } else {
                    self.need("pick");
                    let c = self.cond(d);
                    let a = self.ex(&t, d);
                    let b = self.ex(&t, d);
                    let ta = self.targs(&t);
                    format!("pick{}({}, {}, {})", ta, c, a, b)
                }
            }
            _ => self.bx(&t, d.saturating_sub(1)),
        }
    }

    fn len_expr(&mut self, d: u32) -> String {
        let cands: Vec<Ty> = vec![
            Ty::String,
            Ty::List(Box::new(i64t())),
            Ty::List(Box::new(Ty::String)),
            Ty::Map(Box::new(Ty::String), Box::new(i64t())),
            Ty::Set(Box::new(i64t())),
        ];
        // Prefer something in scope.
        let mut found = vec![];
        for at in self.readable() {
            let vt = self.var(at).ty.clone();
            if matches!(vt, Ty::String | Ty::Str | Ty::List(_) | Ty::Map(..) | Ty::Set(_) | Ty::Arr(..) | Ty::Slice(_)) {
                found.push((self.var(at).name.clone(), at));
            }
        }
        if !found.is_empty() && self.rng.pct(80) {
            let (n, at) = self.rng.pick(&found).clone();
            self.f.touched.push(at);
            return format!("{}.len", n);
        }
        let t = self.rng.pick(&cands).clone();
        if !self.feat.strings && matches!(t, Ty::String) {
            return "0".to_string();
        }
        let e = self.rx(&t, d);
        format!("({}).len", e)
    }

    /// `xs[i]` for a list, array or slice in scope, with the index kept in range.
    fn index_expr(&mut self, elem: &Ty, d: u32) -> Option<String> {
        let mut cands = vec![];
        for at in self.readable() {
            let v = self.var(at);
            match &v.ty {
                Ty::List(e) | Ty::Arr(e, _) | Ty::Slice(e) if &**e == elem => cands.push((v.name.clone(), at)),
                _ => {}
            }
        }
        if cands.is_empty() {
            return None;
        }
        let (n, at) = self.rng.pick(&cands).clone();
        self.f.touched.push(at);
        self.f.lent.push(at);
        self.need("idx");
        let i = self.bx(&i64t(), d);
        let dflt = self.lit(elem);
        let copy = if self.is_plain(elem) { "" } else { ".copy()" };
        Some(format!("(if {n}.len > 0 {{ {n}[idx({i}, {n}.len)]{copy} }} else {{ {dflt} }})"))
    }

    fn method_int(&mut self, d: u32) -> Option<String> {
        if self.f.no_methods {
            return None;
        }
        let mut cands = vec![];
        for at in self.readable() {
            let v = self.var(at);
            let si = match &v.ty {
                Ty::Struct(i) | Ty::Shared(i) => *i,
                Ty::Boxed(b) => match **b {
                    Ty::Struct(i) => i,
                    _ => continue,
                },
                _ => continue,
            };
            for m in &self.structs[si].methods {
                cands.push((format!("{}.{}()", v.name, m), at));
            }
            if self.structs[si].scorer {
                cands.push((format!("{}.score()", v.name), at));
            }
        }
        if cands.is_empty() {
            if self.feat.structs && !self.structs.is_empty() && self.rng.pct(50) {
                let i = self.rng.below(self.structs.len() as u64) as usize;
                if let Some(m) = self.structs[i].methods.first().cloned() {
                    let lit = self.struct_lit(i, d);
                    return Some(format!("({}).{}()", lit, m));
                }
            }
            return None;
        }
        let (c, at) = self.rng.pick(&cands).clone();
        self.f.touched.push(at);
        Some(c)
    }

    fn closure_int(&mut self, d: u32) -> String {
        // A local closure variable, or a closure passed to a helper.
        let mut fns = vec![];
        for at in self.readable() {
            let v = self.var(at);
            if v.ty == Ty::Func(Box::new(i64t()), Box::new(i64t())) {
                fns.push(v.name.clone());
            }
        }
        if !fns.is_empty() && self.rng.pct(50) {
            let f = self.rng.pick(&fns).clone();
            let x = self.bx(&i64t(), d);
            return format!("{}({})", f, x);
        }
        match self.rng.below(4) {
            0 => {
                self.need("apply");
                let c = self.closure_lit(d, false);
                let x = self.bx(&i64t(), d);
                format!("apply({}, {})", c, x)
            }
            1 if !self.pures.is_empty() => {
                self.need("apply");
                let p = self.rng.pick(&self.pures.clone()).clone();
                let x = self.bx(&i64t(), d);
                format!("apply({}, {})", p, x)
            }
            2 => {
                self.need("fold");
                let a = self.fresh("c");
                let b = self.fresh("c");
                self.push_scope();
                self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: false });
                self.f.no_hoist += 1;
                self.declare(&a, i64t(), VK::Const);
                self.declare(&b, i64t(), VK::Const);
                let body = self.bx(&i64t(), d.min(2));
                self.f.no_hoist -= 1;
                self.f.barriers.pop();
                self.pop_scope();
                let xs = self.rx(&Ty::Slice(Box::new(i64t())), d);
                format!("fold({}, ({}, {}) => {})", xs, a, b, body)
            }
            _ => {
                self.need("mkadd");
                self.need("apply");
                let k = self.bx(&i64t(), d);
                let x = self.bx(&i64t(), d);
                format!("apply(mkadd({}), {})", k, x)
            }
        }
    }

    /// `(x) => ...` of type `fn(i64): i64`. An owned closure captures only plain values.
    fn closure_lit(&mut self, d: u32, owned: bool) -> String {
        let p = self.fresh("c");
        self.push_scope();
        self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned, may_change: false });
        self.f.no_hoist += 1;
        self.declare(&p, i64t(), VK::Const);
        let body = self.bx(&i64t(), d.min(2));
        self.f.no_hoist -= 1;
        self.f.barriers.pop();
        self.pop_scope();
        // Nothing gives an owned closure bound to a name its parameter's type.
        if self.rng.pct(50) && !owned {
            format!("({}) => {}", p, body)
        } else {
            format!("({}: i64) => {}", p, body)
        }
    }

    fn iter_int(&mut self, d: u32) -> String {
        let xs = self.rx(&Ty::List(Box::new(i64t())), d);
        let p = self.fresh("c");
        self.push_scope();
        self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: false });
        self.f.no_hoist += 1;
        self.declare(&p, i64t(), VK::Const);
        let body = self.bx(&i64t(), d.min(1));
        let c = self.bx(&Ty::Bool, d.min(1));
        self.f.no_hoist -= 1;
        self.f.barriers.pop();
        self.pop_scope();
        match self.rng.below(4) {
            0 => format!("{}.iter().map(({}) => ({}) & 65535).sum()", paren(&xs), p, body),
            1 => format!("{}.iter().filter(({}) => {}).count()", paren(&xs), p, c),
            2 => format!("{}.iter().map(({}) => {}).filter(({}) => {}).count()", paren(&xs), p, body, p, c),
            _ => format!("{}.iter().enumerate().count()", paren(&xs)),
        }
    }

    fn float_expr(&mut self, t: &Ty, d: u32) -> String {
        match self.rng.below(9) {
            0 | 1 | 2 => {
                let op = *self.rng.pick(&["+", "-", "*", "/"]);
                let a = self.bx(t, d);
                let b = self.bx(t, d);
                format!("({} {} {})", a, op, b)
            }
            3 => {
                let k = self.int_kind();
                let x = self.rx(&Ty::Int(k), d);
                format!("({} as {})", x, self.ty_s(t))
            }
            4 => {
                let other = if *t == Ty::F64 { Ty::F32 } else { Ty::F64 };
                let x = self.rx(&other, d);
                format!("({} as {})", x, self.ty_s(t))
            }
            5 if *t == Ty::F64 => {
                self.uses_math = true;
                let f = *self.rng.pick(&["math.sqrt", "math.abs", "math.floor", "math.ceil", "math.round"]);
                let x = self.bx(t, d);
                if f == "math.sqrt" {
                    format!("math.sqrt(math.abs({}))", x)
                } else {
                    format!("{}({})", f, x)
                }
            }
            6 if *t == Ty::F64 => {
                self.uses_math = true;
                let f = *self.rng.pick(&["math.min", "math.max"]);
                let a = self.bx(t, d);
                let b = self.bx(t, d);
                format!("{}({}, {})", f, a, b)
            }
            7 => {
                let x = self.bx(t, d);
                format!("(-{})", x)
            }
            _ => self.index_expr(t, d).unwrap_or_else(|| self.lit(t)),
        }
    }

    fn bool_expr(&mut self, d: u32) -> String {
        match self.rng.below(16) {
            0 | 1 | 2 => {
                let k = self.int_kind();
                let t = Ty::Int(k);
                let op = *self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);
                let a = self.rx(&t, d);
                let b = self.bx(&t, d);
                if k == IntK::I64 && self.rng.pct(10) {
                    return format!("(Box.new({}) {} Box.new({}))", a, op, b);
                }
                format!("({} {} {})", a, op, b)
            }
            3 if self.feat.floats => {
                let op = *self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);
                let a = self.bx(&Ty::F64, d);
                let b = self.bx(&Ty::F64, d);
                format!("({} {} {})", a, op, b)
            }
            4 => {
                let op = *self.rng.pick(&["&&", "||"]);
                let a = self.bx(&Ty::Bool, d);
                let b = self.bx(&Ty::Bool, d);
                format!("({} {} {})", a, op, b)
            }
            5 => {
                let a = self.bx(&Ty::Bool, d);
                format!("(!{})", a)
            }
            6 | 7 => {
                // Structural equality on some type.
                let t = self.rand_ty(1);
                if !self.is_eq(&t) {
                    return "true".into();
                }
                let op = if self.rng.pct(50) { "==" } else { "!=" };
                let a = self.rx(&t, d);
                // An optional is compared with an optional: `Some(1)`, not `1`.
                let b = if matches!(t, Ty::Opt(_)) { self.rx(&t, d) } else { self.bx(&t, d) };
                format!("({} {} {})", a, op, b)
            }
            8 if self.feat.strings => {
                let s = self.bx(&Ty::String, d);
                let m = *self.rng.pick(&["contains", "starts_with", "ends_with"]);
                let a = self.bx(&Ty::Str, d);
                format!("{}.{}({})", paren(&s), m, a)
            }
            9 if self.feat.strings => {
                let op = *self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);
                let a = self.bx(&Ty::String, d);
                let b = self.bx(&Ty::String, d);
                format!("({} {} {})", a, op, b)
            }
            10 if self.feat.collections => {
                let e = Ty::Int(*self.rng.pick(&[IntK::I64, IntK::I32, IntK::U8]));
                let xs = self.rx(&Ty::List(Box::new(e.clone())), d);
                let x = self.bx(&e, d);
                format!("{}.contains({})", paren(&xs), x)
            }
            11 if self.feat.maps => {
                let k = if self.feat.strings && self.rng.pct(50) { Ty::String } else { i64t() };
                if self.rng.pct(50) {
                    let m = self.bx(&Ty::Map(Box::new(k.clone()), Box::new(i64t())), d);
                    let x = self.bx(&k, d);
                    format!("{}.contains({})", paren(&m), x)
                } else {
                    let s = self.bx(&Ty::Set(Box::new(k.clone())), d);
                    let x = self.bx(&k, d);
                    format!("{}.contains({})", paren(&s), x)
                }
            }
            12 => {
                let e = self.scalar_ty();
                let o = self.rx(&Ty::Opt(Box::new(e)), d);
                if o == "None" {
                    return "true".into();
                }
                let op = if self.rng.pct(50) { "==" } else { "!=" };
                format!("({} {} None)", o, op)
            }
            13 if self.feat.collections && self.feat.closures => {
                let xs = self.rx(&Ty::List(Box::new(i64t())), d);
                let p = self.fresh("c");
                self.push_scope();
                self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: false });
                self.f.no_hoist += 1;
                self.declare(&p, i64t(), VK::Const);
                let c = self.bx(&Ty::Bool, d.min(1));
                self.f.no_hoist -= 1;
                self.f.barriers.pop();
                self.pop_scope();
                let m = if self.rng.pct(50) { "any" } else { "all" };
                format!("{}.iter().{}(({}) => {})", paren(&xs), m, p, c)
            }
            14 if self.feat.strings => {
                let s = self.bx(&Ty::String, d);
                format!("{}.is_empty()", paren(&s))
            }
            15 if self.feat.results => {
                let t = self.call_result_any(d);
                match t {
                    Some(e) => format!("{}.is_ok()", paren(&e)),
                    None => "false".into(),
                }
            }
            _ => self.bx(&Ty::Bool, d.saturating_sub(1)),
        }
    }

    fn char_expr(&mut self, d: u32) -> String {
        match self.rng.below(3) {
            0 => {
                let x = self.bx(&i64t(), d);
                format!("(({} & 127) as char)", x)
            }
            1 => {
                let x = self.rx(&Ty::Int(IntK::U8), d);
                format!("(({} & 127) as char)", x)
            }
            _ => self.lit(&Ty::Char),
        }
    }

    fn str_expr(&mut self, d: u32) -> String {
        match self.rng.below(4) {
            0 => {
                let s = self.bx(&Ty::String, d);
                format!("{}.trim()", paren(&s))
            }
            1 => self.interp(d),
            _ => self.place_value(&Ty::String, false).unwrap_or_else(|| self.str_lit()),
        }
    }

    /// An interpolated string.
    fn interp(&mut self, d: u32) -> String {
        let n = self.rng.range(1, 3);
        let mut s = String::from("\"");
        for _ in 0..n {
            if self.rng.pct(50) {
                s.push_str(self.rng.pick(&["a", " ", "=", "x:", "[", "]", "\\{", "é", "\\n"]));
            }
            let t = if self.rng.pct(60) { self.scalar_ty() } else { self.rand_ty(1) };
            let e = self.rx(&t, d.min(2));
            if e.contains('"') && self.rng.pct(50) {
                // A string literal inside an interpolation is fine; keep some.
            }
            let spec = self.fmt_spec(&t);
            s.push('{');
            s.push_str(&e);
            s.push_str(&spec);
            s.push('}');
        }
        s.push('"');
        s
    }

    fn fmt_spec(&mut self, t: &Ty) -> String {
        if !self.rng.pct(35) {
            return String::new();
        }
        match t {
            Ty::F64 | Ty::F32 => match self.rng.below(3) {
                0 => format!(":.{}", self.rng.below(5)),
                1 => format!(":{}", self.rng.range(1, 12)),
                _ => format!(":<{}", self.rng.range(1, 8)),
            },
            Ty::Int(k) => match self.rng.below(4) {
                0 if !k.signed() => ":x".to_string(),
                1 => format!(":0{}", self.rng.range(1, 9)),
                2 => format!(":<{}", self.rng.range(1, 8)),
                _ => format!(":>{}", self.rng.range(1, 8)),
            },
            Ty::String | Ty::Str | Ty::Bool | Ty::Char => match self.rng.below(2) {
                0 => format!(":<{}", self.rng.range(1, 8)),
                _ => format!(":{}", self.rng.range(1, 8)),
            },
            _ => String::new(),
        }
    }

    fn string_expr(&mut self, d: u32) -> Option<String> {
        if !self.feat.strings {
            return Some(self.str_lit());
        }
        Some(match self.rng.below(12) {
            0 | 1 | 2 => self.interp(d),
            3 => {
                let s = self.bx(&Ty::String, d);
                let m = *self.rng.pick(&["to_upper", "to_lower"]);
                format!("{}.{}()", paren(&s), m)
            }
            4 => {
                let s = self.bx(&Ty::String, d);
                let a = self.rng.pick(&["\"a\"", "\" \"", "\"cat\"", "\",\""]).to_string();
                let b = self.str_lit();
                format!("{}.replace({}, {})", paren(&s), a, b)
            }
            5 => {
                let s = self.bx(&Ty::String, d);
                format!("{}.repeat({})", paren(&s), self.rng.range(0, 3))
            }
            6 => {
                let s = self.bx(&Ty::String, d);
                format!("{}.trim().copy()", paren(&s))
            }
            7 if self.feat.collections => {
                let xs = self.rx(&Ty::List(Box::new(Ty::String)), d);
                let sep = self.rng.pick(&["\",\"", "\"\"", "\" - \""]).to_string();
                format!("{}.join({})", paren(&xs), sep)
            }
            8 => {
                // A slice of ASCII text, kept inside it.
                let s = self.place_value(&Ty::String, false)?;
                if !self.ascii_only() {
                    return None;
                }
                let a = self.rng.range(0, 3);
                let b = a + self.rng.range(0, 3);
                format!("(if {s}.len >= {b} {{ {s}[{a}..{b}].copy() }} else {{ {s}.copy() }})")
            }
            9 => "String.new()".to_string(),
            10 => {
                let t = self.rand_ty(1);
                let e = self.rx(&t, d);
                format!("\"{{{}}}\"", e)
            }
            _ => {
                let s = self.bx(&Ty::String, d);
                format!("{}.copy()", paren(&s))
            }
        })
    }

    /// Whether every text the program makes is ASCII, so byte slices stay on characters.
    fn ascii_only(&self) -> bool {
        false
    }

    fn list_expr(&mut self, e: &Ty, d: u32, _own: bool) -> Option<String> {
        if !self.feat.collections {
            return None;
        }
        match self.rng.below(6) {
            0 | 1 => {
                let n = self.rng.range(1, 4);
                let items: Vec<String> = (0..n).map(|_| self.ex(e, d)).collect();
                Some(format!("[{}]", items.join(", ")))
            }
            2 => {
                let x = self.ex(e, d);
                Some(format!("List<{}>.filled({}, {})", self.ty_s(e), x, self.rng.range(0, 4)))
            }
            3 if *e == i64t() && self.feat.closures => {
                let xs = self.rx(&Ty::List(Box::new(i64t())), d);
                let c = self.closure_lit(d, false);
                if self.rng.pct(50) {
                    Some(format!("{}.iter().map({}).to_list()", paren(&xs), c))
                } else {
                    let p = self.fresh("c");
                    self.push_scope();
                    self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: false });
                    self.f.no_hoist += 1;
                    self.declare(&p, i64t(), VK::Const);
                    let cnd = self.bx(&Ty::Bool, 1);
                    self.f.no_hoist -= 1;
                    self.f.barriers.pop();
                    self.pop_scope();
                    Some(format!("{}.iter().filter(({}) => {}).to_list()", paren(&xs), p, cnd))
                }
            }
            4 if *e == Ty::String && self.feat.maps => {
                let m = self.bx(&Ty::Map(Box::new(Ty::String), Box::new(i64t())), d);
                Some(format!("{}.keys().to_list()", paren(&m)))
            }
            _ => Some(format!("List<{}>.new()", self.ty_s(e))),
        }
    }

    fn opt_expr(&mut self, e: &Ty, d: u32, _own: bool) -> Option<String> {
        // The value inside is moved or copied into the optional.
        let own = true;
        match self.rng.below(5) {
            0 => Some("None".to_string()),
            1 => {
                let x = self.gen(e, d, own);
                Some(format!("Some({})", x))
            }
            2 => Some(self.gen(e, d, own)),
            3 if self.feat.maps && self.is_plain(e) => {
                let m = self.bx(&Ty::Map(Box::new(Ty::String), Box::new(e.clone())), d);
                let k = self.bx(&Ty::Str, d);
                Some(format!("{}.get({})", paren(&m), k))
            }
            _ => {
                let c = self.cond(d);
                let x = self.gen(e, d, own);
                Some(format!("(if {} {{ Some({}) }} else {{ None }})", c, x))
            }
        }
    }

    /// `match` over an enum value, as an expression of type `ty`.
    fn match_expr(&mut self, ty: &Ty, d: u32, _own: bool) -> Option<String> {
        let ei = self.rng.below(self.enums.len() as u64) as usize;
        let scrut = self.bx(&Ty::Enum(ei), d);
        // A value made here is freed when the `match` ends, so an arm that gives a view may not
        // give one into what it binds (E0318). A variable, or a field of one, lives on.
        let view_of_temporary = matches!(ty, Ty::Str | Ty::Slice(_)) && !is_place(&scrut);
        let e = self.enums[ei].clone();
        let mut arms = vec![];
        let mut covered_all = true;
        for (vn, fields) in &e.variants {
            if self.rng.pct(25) && arms.len() > 0 {
                covered_all = false;
                continue;
            }
            self.push_scope();
            let mut pats = vec![];
            for (_, ft) in fields {
                if self.rng.pct(30) {
                    pats.push("_".to_string());
                } else {
                    let b = self.fresh("b");
                    self.declare(&b, ft.clone(), VK::View);
                    pats.push(b);
                }
            }
            let pat = if fields.is_empty() { vn.clone() } else { format!("{}({})", vn, pats.join(", ")) };
            let guard = if self.rng.pct(20) {
                self.f.no_hoist += 1;
                let saved = std::mem::replace(&mut self.f.may_move, 0);
                let g = self.cond(1);
                self.f.may_move = saved;
                self.f.no_hoist -= 1;
                covered_all = false;
                format!(" if {}", g)
            } else {
                String::new()
            };
            if view_of_temporary {
                for v in self.f.scopes.last_mut().unwrap() {
                    v.excluded = true;
                }
            }
            self.f.no_hoist += 1;
            let body = self.gen(ty, d, true);
            self.f.no_hoist -= 1;
            self.pop_scope();
            arms.push(format!("{}{} => {}", pat, guard, body));
        }
        if !covered_all || self.rng.pct(10) {
            self.f.no_hoist += 1;
            let body = self.gen(ty, d, true);
            self.f.no_hoist -= 1;
            arms.push(format!("_ => {}", body));
        }
        Some(format!("(match {} {{ {} }})", scrut, arms.join(", ")))
    }

    fn int_match_expr(&mut self, ty: &Ty, d: u32, _own: bool) -> Option<String> {
        let k = self.int_kind();
        let scrut = self.rx(&Ty::Int(k), d);
        let mut arms = vec![];
        let mut used = BTreeSet::new();
        for _ in 0..self.rng.range(1, 3) {
            let a = self.int_lit(k);
            if !used.insert(a.clone()) {
                continue;
            }
            let pat = if self.rng.pct(30) {
                let b = self.int_lit(k);
                if used.insert(b.clone()) {
                    format!("{} | {}", a, b)
                } else {
                    a
                }
            } else {
                a
            };
            self.f.no_hoist += 1;
            let body = self.gen(ty, d, true);
            self.f.no_hoist -= 1;
            arms.push(format!("{} => {}", pat.replace(['(', ')'], ""), body));
        }
        if self.rng.pct(40) {
            let b = self.fresh("b");
            self.push_scope();
            self.declare(&b, Ty::Int(k), VK::Const);
            self.f.no_hoist += 1;
            let saved = std::mem::replace(&mut self.f.may_move, 0);
            let g = self.cond(1);
            self.f.may_move = saved;
            let body = self.gen(ty, d, true);
            self.f.no_hoist -= 1;
            self.pop_scope();
            arms.push(format!("{} if {} => {}", b, g, body));
        }
        self.f.no_hoist += 1;
        let body = self.gen(ty, d, true);
        self.f.no_hoist -= 1;
        arms.push(format!("_ => {}", body));
        Some(format!("(match {} {{ {} }})", scrut, arms.join(", ")))
    }

    /// A call of a generated function returning `ty`. Calls that take the trace are hoisted into
    /// a `const` before the statement, so that two `mut t` never meet in one expression.
    fn call_returning(&mut self, ty: &Ty, d: u32) -> Option<String> {
        let cands: Vec<usize> = (0..self.fns.len())
            .filter(|&i| i < self.f.index && self.fns[i].ret.as_ref() == Some(ty) && !self.fns[i].is_async && self.fns[i].cost * self.f.mult <= BUDGET)
            .collect();
        if cands.is_empty() || self.f.no_hoist > 0 || !self.f.trace {
            return None;
        }
        let i = *self.rng.pick(&cands);
        let call = self.call_text(i, d)?;
        let name = self.fresh("r");
        let tys = self.ty_s(ty);
        self.f.pending.push(format!("const {}: {} = {}", name, tys, call));
        self.declare(&name, ty.clone(), VK::Const);
        self.f.cost += self.fns[i].cost * self.f.mult;
        // The value is a fresh local: move it or copy it like any other.
        if self.is_plain(ty) || self.rng.pct(50) {
            let at = self.find_var(&name).unwrap();
            if !self.is_plain(ty) {
                self.var_mut(at).moved = true;
            }
            Some(name)
        } else {
            Some(format!("{}.copy()", name))
        }
    }

    /// A call of a fallible function, as an expression of a `Result` type.
    fn call_result_any(&mut self, d: u32) -> Option<String> {
        let cands: Vec<usize> = (0..self.fns.len())
            .filter(|&i| i < self.f.index && matches!(self.fns[i].ret, Some(Ty::Res(..))) && !self.fns[i].is_async && self.fns[i].cost * self.f.mult <= BUDGET)
            .collect();
        if cands.is_empty() || self.f.no_hoist > 0 || !self.f.trace {
            return None;
        }
        let i = *self.rng.pick(&cands);
        let call = self.call_text(i, d)?;
        let name = self.fresh("r");
        let ty = self.fns[i].ret.clone().unwrap();
        let tys = self.ty_s(&ty);
        self.f.pending.push(format!("const {}: {} = {}", name, tys, call));
        self.declare(&name, ty, VK::Const);
        self.f.cost += self.fns[i].cost * self.f.mult;
        Some(name)
    }

    /// The text of a call of function `i`, with its arguments. Variables passed as `mut` are
    /// excluded from the other arguments, which may not overlap them.
    fn call_text(&mut self, i: usize, d: u32) -> Option<String> {
        let sig = self.fns[i].clone();
        let mut args: Vec<Option<String>> = vec![None; sig.params.len()];
        let mut excluded = vec![];
        for (pi, p) in sig.params.iter().enumerate() {
            if p.mode == Mode::Mut {
                let ty = p.ty.clone();
                let cands = self.changeable(&|t| t == &ty);
                let cands: Vec<_> = cands.into_iter().filter(|at| !excluded.contains(at)).collect();
                let at = if cands.is_empty() || self.rng.pct(30) {
                    // A fresh variable for it.
                    let name = self.fresh("m");
                    let init = self.ex(&ty, d.min(2));
                    let tys = self.ty_s(&ty);
                    self.f.pending.push(format!("var {}: {} = {}", name, tys, init));
                    self.declare(&name, ty.clone(), VK::Var);
                    self.find_var(&name).unwrap()
                } else {
                    *self.rng.pick(&cands)
                };
                excluded.push(at);
                self.var_mut(at).excluded = true;
                args[pi] = Some(format!("mut {}", self.var(at).name.clone()));
            }
        }
        // Owned arguments before read-only ones: a variable moved into one is not read by another.
        for mode in [Mode::Own, Mode::Read] {
            for (pi, p) in sig.params.iter().enumerate() {
                if p.mode != mode {
                    continue;
                }
                let a = match p.mode {
                    Mode::Own => self.ex(&p.ty, d),
                    _ => {
                        // Made last but not always written last: a branch of it that moved a
                        // variable would take it from an owned argument after it.
                        let saved = std::mem::replace(&mut self.f.may_move, 0);
                        let a = self.bx(&p.ty, d);
                        self.f.may_move = saved;
                        a
                    }
                };
                args[pi] = Some(a);
            }
        }
        for at in excluded {
            self.var_mut(at).excluded = false;
        }
        let mut parts = vec![];
        if sig.trace {
            parts.push("mut t".to_string());
        }
        for (pi, a) in args.into_iter().enumerate() {
            let a = a.unwrap();
            if self.rng.pct(10) {
                parts.push(format!("{}: {}", sig.params[pi].name, a));
            } else {
                parts.push(a);
            }
        }
        // Named arguments may come in any order only after the positional ones; keep it simple:
        // once one is named, name the rest too.
        let mut named = false;
        let mut fixed = vec![];
        let offset = if sig.trace { 1 } else { 0 };
        for (j, p) in parts.into_iter().enumerate() {
            if j >= offset && (named || p.starts_with(&format!("{}: ", sig.params[j - offset].name))) {
                named = true;
                let pn = &sig.params[j - offset].name;
                if p.starts_with(&format!("{}: ", pn)) {
                    fixed.push(p);
                } else {
                    fixed.push(format!("{}: {}", pn, p));
                }
            } else {
                fixed.push(p);
            }
        }
        Some(format!("{}({})", sig.name, fixed.join(", ")))
    }

    // ---------- statements ----------

    fn block(&mut self, n: u32, d: u32) {
        self.push_scope();
        let mut i = 0;
        while i < n {
            let ended = self.stmt(d);
            i += 1;
            if ended {
                break;
            }
        }
        self.pop_scope();
    }

    /// One statement. Returns whether it always leaves the block (nothing may follow it).
    fn stmt(&mut self, d: u32) -> bool {
        self.f.touched.clear();
        self.f.lent.clear();
        let f = self.feat.clone();
        let in_loop = self.f.loops > 0;
        let w = [
            14,                                                  // 0 declaration
            8,                                                   // 1 assignment
            10,                                                  // 2 trace
            if self.f.print { 5 } else { 0 },                    // 3 print
            if d > 0 { 6 } else { 0 },                           // 4 if
            if d > 0 { 4 } else { 0 },                           // 5 for range
            if d > 0 && f.collections { 4 } else { 0 },          // 6 for each
            if d > 0 { 2 } else { 0 },                           // 7 while
            if d > 0 { 4 } else { 0 },                           // 8 match
            if f.collections { 6 } else { 0 },                   // 9 collection ops
            if d > 0 && f.defer { 2 } else { 0 },                // 10 defer block
            if self.f.no_return == 0 { 2 } else { 0 },           // 11 early return
            if in_loop { 3 } else { 0 },                         // 12 break / continue
            if d > 0 && f.views { 2 } else { 0 },                // 13 view block
            if d > 0 && f.closures { 3 } else { 0 },             // 14 closures
            if f.shared && !self.structs.is_empty() { 2 } else { 0 }, // 15 shared
            if d > 0 { 3 } else { 0 },                           // 16 if const / while const
            if f.results && self.f.trace { 3 } else { 0 },       // 17 ? and results
            if f.structs { 3 } else { 0 },                       // 18 struct updates and methods
            if f.multiline && f.strings { 1 } else { 0 },        // 19 multi-line string
            if self.f.is_async { 4 } else { 0 },                 // 20 await
            if f.interfaces && self.has_scorer { 1 } else { 0 }, // 21 interfaces
            if f.mutex && (self.f.is_async || self.f.print) { 2 } else { 0 }, // 22 mutexes and threads
            if f.select && (self.f.is_async || self.f.print) { 2 } else { 0 }, // 23 select
        ];
        match self.rng.weighted(&w) {
            0 if self.rng.pct(15) => self.s_extra(d),
            0 => self.s_decl(d),
            1 => self.s_assign(d),
            2 => self.s_trace(d),
            3 => self.s_print(d),
            4 => return self.s_if(d),
            5 => self.s_for_range(d),
            6 => self.s_for_each(d),
            7 => self.s_while(d),
            8 => self.s_match(d),
            9 => self.s_collection(d),
            10 => self.s_defer(d),
            11 => return self.s_return(d),
            12 => return self.s_break(d),
            13 => self.s_view(d),
            14 => self.s_closure(d),
            15 => self.s_shared(d),
            16 => self.s_if_const(d),
            17 => self.s_result(d),
            18 => self.s_struct(d),
            19 => self.s_multiline(d),
            20 => self.s_await(d),
            21 => self.s_interface(d),
            22 => self.s_mutex(d),
            _ => self.s_select(d),
        }
        false
    }

    fn expr_depth(&mut self) -> u32 {
        self.rng.range(1, 3) as u32
    }

    fn s_decl(&mut self, _d: u32) {
        let ty = self.rand_ty(2);
        let ed = self.expr_depth();
        self.f.may_move += 1;
        let e = self.ex(&ty, ed);
        self.f.may_move -= 1;
        let mutable = self.rng.pct(50);
        let name = self.fresh("v");
        self.flush_pending();
        let kw = if mutable { "var" } else { "const" };
        let annotate = !(matches!(ty, Ty::Int(IntK::I64) | Ty::Bool) && self.rng.pct(30) && !e.starts_with("(if") && !e.starts_with("(match"));
        if annotate {
            let tys = self.ty_s(&ty);
            self.line(&format!("{} {}: {} = {}", kw, name, tys, e));
        } else {
            self.line(&format!("{} {} = {}", kw, name, e));
        }
        self.declare(&name, ty, if mutable { VK::Var } else { VK::Const });
    }

    fn s_assign(&mut self, _d: u32) {
        let cands = self.changeable(&|t| !matches!(t, Ty::Func(..)));
        if cands.is_empty() {
            return self.s_trace(1);
        }
        let at = *self.rng.pick(&cands);
        let v = self.var(at).clone();
        let ed = self.expr_depth();
        // A field of a struct, sometimes.
        if let Ty::Struct(si) = &v.ty {
            if self.rng.pct(60) {
                let fl = self.rng.pick(&self.structs[*si].fields.clone()).clone();
                self.var_mut(at).excluded = true;
                let e = self.ex(&fl.ty, ed);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                self.line(&format!("{}.{} = {}", v.name, fl.name, e));
                return;
            }
        }
        match &v.ty {
            Ty::Int(k) if self.rng.pct(50) => {
                let k = *k;
                let op = *self.rng.pick(&["^=", "|=", "&=", "+=", "-=", "*=", "<<=", ">>=", "/=", "%="]);
                self.var_mut(at).excluded = true;
                let e = self.bx(&Ty::Int(k), ed);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                let m = k.mul_mask();
                match op {
                    "+=" | "*=" => {
                        self.line(&format!("{} &= {}", v.name, m));
                        self.line(&format!("{} {} {} & {}", v.name, op, paren(&e), m));
                    }
                    "-=" => {
                        if k.signed() {
                            self.line(&format!("{} &= {}", v.name, m));
                            self.line(&format!("{} -= {} & {}", v.name, paren(&e), m));
                        } else {
                            self.line(&format!("{} |= {}", v.name, m + 1));
                            self.line(&format!("{} -= {} & {}", v.name, paren(&e), m));
                        }
                    }
                    "<<=" | ">>=" => self.line(&format!("{} {} {} & {}", v.name, op, paren(&e), k.bits() - 1)),
                    "/=" | "%=" => self.line(&format!("{} {} ({} & {}) + 1", v.name, op, paren(&e), m)),
                    _ => self.line(&format!("{} {} {}", v.name, op, e)),
                }
            }
            _ => {
                self.var_mut(at).excluded = true;
                let e = self.ex(&v.ty, ed);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                self.line(&format!("{} = {}", v.name, e));
            }
        }
    }

    fn s_trace(&mut self, _d: u32) {
        if !self.f.trace {
            return;
        }
        let ty = if self.rng.pct(60) { self.scalar_ty() } else { self.rand_ty(2) };
        let ed = self.expr_depth();
        let e = self.rx(&ty, ed);
        let h = self.hash_of(&ty, &e);
        self.flush_pending();
        self.line(&format!("mix(mut t, {})", h));
    }

    fn s_print(&mut self, _d: u32) {
        let ed = self.expr_depth();
        if self.rng.pct(50) && self.feat.strings {
            let s = self.interp(ed);
            self.flush_pending();
            self.line(&format!("print({})", s));
        } else {
            let ty = self.rand_ty(2);
            let e = self.rx(&ty, ed);
            self.flush_pending();
            self.line(&format!("print({})", e));
        }
    }

    fn sub_n(&mut self) -> u32 {
        self.rng.range(1, 4) as u32
    }

    fn s_if(&mut self, d: u32) -> bool {
        let c = self.cond(2);
        self.flush_pending();
        self.line(&format!("if {} {{", c));
        self.ind += 1;
        let n = self.sub_n();
        self.block(n, d - 1);
        self.ind -= 1;
        let mut chain = 0;
        loop {
            if chain < 2 && self.rng.pct(25) {
                // An `else if` condition cannot hoist: it would run before the first branch.
                self.f.no_hoist += 1;
                let c = self.cond(2);
                self.f.no_hoist -= 1;
                self.line(&format!("}} else if {} {{", c));
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                chain += 1;
                continue;
            }
            break;
        }
        if self.rng.pct(50) {
            self.line("} else {");
            self.ind += 1;
            let n = self.sub_n();
            self.block(n, d - 1);
            self.ind -= 1;
        }
        self.line("}");
        false
    }

    fn loop_body(&mut self, iters: u64, d: u32, setup: &dyn Fn(&mut Gen)) {
        self.f.loops += 1;
        let old = self.f.mult;
        self.f.mult = self.f.mult.saturating_mul(iters.max(1));
        self.ind += 1;
        self.push_scope();
        setup(self);
        let n = self.sub_n();
        self.block(n, d - 1);
        self.pop_scope();
        self.ind -= 1;
        self.f.mult = old;
        self.f.loops -= 1;
    }

    fn s_for_range(&mut self, d: u32) {
        let i = self.fresh("ix");
        let lo = self.rng.range(-3, 3);
        let n = self.rng.range(0, 6);
        let hdr = match self.rng.below(5) {
            0 => format!("for {} in {}..={} {{", i, lo, lo + n),
            1 => format!("for {} in ({}..{}).step({}) {{", i, lo, lo + n * 2, self.rng.range(1, 3)),
            2 => {
                // Up to a value computed at run time, kept small.
                let e = self.bx(&i64t(), 1);
                format!("for {} in 0..({} & 7) {{", i, paren(&e))
            }
            _ => format!("for {} in {}..{} {{", i, lo, lo + n),
        };
        self.flush_pending();
        self.line(&hdr);
        let iname = i.clone();
        let ivar = self.rng.pct(70);
        self.loop_body(8, d, &move |g: &mut Gen| {
            if ivar {
                g.declare(&iname, i64t(), VK::Const);
            }
        });
        self.line("}");
    }

    fn s_for_each(&mut self, d: u32) {
        // Over a list, an array, a map, a set, a string's pieces, or an iterator chain.
        let mut cands = vec![];
        for at in self.readable() {
            let v = self.var(at);
            if matches!(v.ty, Ty::List(_) | Ty::Arr(..) | Ty::Slice(_) | Ty::Map(..) | Ty::Set(_) | Ty::String | Ty::Str) {
                cands.push(at);
            }
        }
        if cands.is_empty() {
            return self.s_for_range(d);
        }
        let at = *self.rng.pick(&cands);
        let v = self.var(at).clone();
        let x = self.fresh("x");
        let k = self.fresh("k");
        let changeable = self.can_change(at);
        let (hdr, binds): (String, Vec<(String, Ty, VK)>) = match &v.ty {
            Ty::List(e) | Ty::Arr(e, _) | Ty::Slice(e) => {
                let e = (**e).clone();
                match self.rng.below(5) {
                    0 => (format!("for {}, {} in {} {{", k, x, v.name), vec![(k.clone(), i64t(), VK::Const), (x.clone(), e, VK::View)]),
                    1 if changeable && matches!(e, Ty::Int(_)) && !matches!(v.ty, Ty::Slice(_)) => {
                        (format!("for mut {} in {} {{", x, v.name), vec![(x.clone(), e, VK::MutParam)])
                    }
                    2 => (format!("for ({}, {}) in {}.iter().enumerate() {{", k, x, v.name), vec![(k.clone(), i64t(), VK::Const), (x.clone(), e, VK::View)]),
                    _ => (format!("for {} in {} {{", x, v.name), vec![(x.clone(), e, VK::View)]),
                }
            }
            Ty::Map(kt, vt) => {
                let (kt, vt) = ((**kt).clone(), (**vt).clone());
                match self.rng.below(3) {
                    0 => (format!("for {} in {}.keys() {{", k, v.name), vec![(k.clone(), kt, VK::View)]),
                    1 => (format!("for {} in {}.values() {{", x, v.name), vec![(x.clone(), vt, VK::View)]),
                    _ => (format!("for {}, {} in {} {{", k, x, v.name), vec![(k.clone(), kt, VK::View), (x.clone(), vt, VK::View)]),
                }
            }
            Ty::Set(e) => (format!("for {} in {} {{", x, v.name), vec![(x.clone(), (**e).clone(), VK::View)]),
            _ => match self.rng.below(4) {
                0 => (format!("for {} in {}.chars() {{", x, v.name), vec![(x.clone(), Ty::Char, VK::Const)]),
                1 => (format!("for {} in {}.bytes() {{", x, v.name), vec![(x.clone(), Ty::Int(IntK::U8), VK::Const)]),
                2 => (format!("for {} in {}.split(\",\") {{", x, v.name), vec![(x.clone(), Ty::Str, VK::View)]),
                _ => (format!("for {} in {}.lines() {{", x, v.name), vec![(x.clone(), Ty::Str, VK::View)]),
            },
        };
        self.flush_pending();
        self.line(&hdr);
        // While a `for mut` element is in use, the list is reached only through it.
        let mutable = hdr.starts_with("for mut");
        self.var_mut(at).frozen += 1;
        if mutable {
            self.var_mut(at).excluded = true;
        }
        self.loop_body(8, d, &move |g: &mut Gen| {
            for (n, t, kind) in &binds {
                g.declare(n, t.clone(), *kind);
            }
        });
        self.var_mut(at).frozen -= 1;
        if mutable {
            self.var_mut(at).excluded = false;
        }
        self.line("}");
    }

    fn s_while(&mut self, d: u32) {
        // A counted loop, or draining a list with `while const`.
        let lists = self.changeable(&|t| matches!(t, Ty::List(_)));
        if !lists.is_empty() && self.rng.pct(40) {
            let at = *self.rng.pick(&lists);
            let v = self.var(at).clone();
            let Ty::List(e) = v.ty.clone() else { unreachable!() };
            let x = self.fresh("x");
            self.line(&format!("while const {} = {}.pop() {{", x, v.name));
            self.var_mut(at).frozen += 1;
            let e2 = (*e).clone();
            let xn = x.clone();
            self.loop_body(8, d, &move |g: &mut Gen| g.declare(&xn, e2.clone(), VK::Const));
            self.var_mut(at).frozen -= 1;
            self.line("}");
            return;
        }
        let i = self.fresh("w");
        let n = self.rng.range(0, 6);
        self.line(&format!("var {} = 0", i));
        self.line(&format!("while {} < {} {{", i, n));
        let iname = i.clone();
        self.loop_body(6, d, &move |g: &mut Gen| {
            g.ind += 0;
            g.line(&format!("{} += 1", iname));
        });
        self.line("}");
        // The counter is a variable of the enclosing block.
        self.declare(&i, i64t(), VK::Const);
    }

    /// Runs a statement whose head's variables stay frozen for the whole statement.
    fn frozen_head(&mut self, d: u32, f: fn(&mut Gen, u32)) {
        self.f.touched.clear();
        self.f.auto_freeze = true;
        self.f.freeze_stack.push(vec![]);
        f(self, d);
        self.f.auto_freeze = false;
        for at in self.f.freeze_stack.pop().unwrap() {
            self.var_mut(at).frozen -= 1;
        }
    }

    fn s_match(&mut self, d: u32) {
        self.frozen_head(d, Gen::s_match_inner)
    }

    fn s_match_inner(&mut self, d: u32) {
        let choice = self.rng.below(5);
        match choice {
            0 if self.feat.enums && !self.enums.is_empty() => {
                let ei = self.rng.below(self.enums.len() as u64) as usize;
                let e = self.enums[ei].clone();
                // Matching a variable lets arms bind its parts as views; `mut` bindings change it.
                // Sometimes a variable, whose number fields the arms change through `mut` bindings.
                let mut vars = self.changeable(&|t| *t == Ty::Enum(ei));
                let with_ints = e.variants.iter().any(|v| v.1.iter().any(|f| matches!(f.1, Ty::Int(_))));
                if vars.is_empty() && with_ints && self.rng.pct(40) {
                    let name = self.fresh("v");
                    let lit = self.enum_lit(ei, 1);
                    self.flush_pending();
                    // That was for the declaration: the scrutinee is still to come.
                    self.f.auto_freeze = true;
                    self.line(&format!("var {}: {} = {}", name, e.name, lit));
                    self.declare(&name, Ty::Enum(ei), VK::Var);
                    vars = vec![self.find_var(&name).unwrap()];
                }
                let by_mut = !vars.is_empty() && self.rng.pct(60);
                // While `mut` bindings are in use, the variable is reached only through them.
                let mut hidden = None;
                let scrut = if by_mut {
                    let at = *self.rng.pick(&vars);
                    self.var_mut(at).excluded = true;
                    hidden = Some(at);
                    self.var(at).name.clone()
                } else {
                    self.bx(&Ty::Enum(ei), 2)
                };
                self.flush_pending();
                self.line(&format!("match {} {{", scrut));
                self.ind += 1;
                let mut all = true;
                for (vn, fields) in &e.variants {
                    if self.rng.pct(25) {
                        all = false;
                        continue;
                    }
                    let mut pats = vec![];
                    let mut binds = vec![];
                    for (_, ft) in fields {
                        if self.rng.pct(30) {
                            pats.push("_".to_string());
                        } else {
                            let b = self.fresh("b");
                            let m = by_mut && matches!(ft, Ty::Int(_)) && self.rng.pct(70);
                            binds.push((b.clone(), ft.clone(), m));
                            pats.push(if m { format!("mut {}", b) } else { b });
                        }
                    }
                    let pat = if fields.is_empty() { vn.clone() } else { format!("{}({})", vn, pats.join(", ")) };
                    self.push_scope();
                    for (b, t, m) in &binds {
                        self.declare(b, t.clone(), if *m { VK::MutParam } else { VK::View });
                    }
                    let guard = if self.rng.pct(20) {
                        self.f.no_hoist += 1;
                        let g = self.cond(1);
                        self.f.no_hoist -= 1;
                        all = false;
                        format!(" if {}", g)
                    } else {
                        String::new()
                    };
                    self.line(&format!("{}{} => {{", pat, guard));
                    self.ind += 1;
                    let n = self.sub_n();
                    self.block(n, d - 1);
                    self.ind -= 1;
                    self.line("}");
                    self.pop_scope();
                }
                if !all {
                    self.line("_ => {");
                    self.ind += 1;
                    let n = self.sub_n();
                    self.block(n, d - 1);
                    self.ind -= 1;
                    self.line("}");
                }
                self.ind -= 1;
                self.line("}");
                if let Some(at) = hidden {
                    self.var_mut(at).excluded = false;
                }
            }
            1 => {
                // Over an optional.
                let et = self.scalar_ty();
                let scrut = self.rx(&Ty::Opt(Box::new(et.clone())), 2);
                self.flush_pending();
                self.line(&format!("match {} {{", scrut));
                self.ind += 1;
                let b = self.fresh("b");
                self.push_scope();
                self.declare(&b, et.clone(), VK::View);
                let guard = if self.rng.pct(40) {
                    self.f.no_hoist += 1;
                    let saved = std::mem::replace(&mut self.f.may_move, 0);
                    let g = self.cond(1);
                    self.f.may_move = saved;
                    self.f.no_hoist -= 1;
                    format!(" if {}", g)
                } else {
                    String::new()
                };
                self.line(&format!("Some({}){} => {{", b, guard));
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                self.pop_scope();
                if !guard.is_empty() {
                    self.line("Some(_) => {}");
                }
                self.line("None => {");
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
            2 if self.feat.strings => {
                let scrut = self.bx(&Ty::String, 2);
                self.flush_pending();
                self.line(&format!("match {} {{", scrut));
                self.ind += 1;
                let a = self.str_lit();
                self.line(&format!("{} => {{", a));
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                self.line("_ => {");
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
            3 => {
                // Over a tuple.
                let a = self.bx(&i64t(), 2);
                let b = self.bx(&Ty::Bool, 2);
                self.flush_pending();
                self.line(&format!("match ({}, {}) {{", a, b));
                self.ind += 1;
                let n0 = self.rng.range(-2, 3);
                self.line(&format!("({}, true) => {{", n0));
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                let bn = self.fresh("b");
                let lim = self.rng.range(-5, 5);
                self.line(&format!("({}, _) if {} > {} => {{", bn, bn, lim));
                self.ind += 1;
                self.push_scope();
                self.declare(&bn, i64t(), VK::Const);
                let n = self.sub_n();
                self.block(n, d - 1);
                self.pop_scope();
                self.ind -= 1;
                self.line("}");
                self.line("_ => {}");
                self.ind -= 1;
                self.line("}");
            }
            _ => {
                let k = self.int_kind();
                let scrut = self.rx(&Ty::Int(k), 2);
                self.flush_pending();
                self.line(&format!("match {} {{", scrut));
                self.ind += 1;
                let mut used = BTreeSet::new();
                for _ in 0..self.rng.range(1, 3) {
                    let a = self.int_lit(k).replace(['(', ')'], "");
                    if !used.insert(a.clone()) {
                        continue;
                    }
                    self.line(&format!("{} => {{", a));
                    self.ind += 1;
                    let n = self.sub_n();
                    self.block(n, d - 1);
                    self.ind -= 1;
                    self.line("}");
                }
                self.line("_ => {");
                self.ind += 1;
                let n = self.sub_n();
                self.block(n, d - 1);
                self.ind -= 1;
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
        }
    }

    fn s_collection(&mut self, d: u32) {
        let cands = self.changeable(&|t| matches!(t, Ty::List(_) | Ty::Map(..) | Ty::Set(_) | Ty::String | Ty::Arr(..)));
        if cands.is_empty() {
            return self.s_decl(d);
        }
        let at = *self.rng.pick(&cands);
        let v = self.var(at).clone();
        let n = v.name.clone();
        self.var_mut(at).excluded = true;
        let line = match &v.ty {
            Ty::List(e) => {
                let e = (**e).clone();
                match self.rng.below(12) {
                    0 | 1 | 2 => {
                        self.f.may_move += 1;
                        let x = self.ex(&e, 2);
                        self.f.may_move -= 1;
                        format!("{}.push({})", n, x)
                    }
                    3 => format!("_ = {}.pop()", n),
                    4 => {
                        let x = self.ex(&e, 2);
                        let i = self.bx(&i64t(), 1);
                        self.need("idx");
                        format!("{}.insert(idx({}, {}.len + 1), {})", n, i, n, x)
                    }
                    5 => {
                        let i = self.bx(&i64t(), 1);
                        self.need("idx");
                        format!("if {n}.len > 0 {{\n{}    _ = {n}.remove(idx({i}, {n}.len))\n{}}}", self.pad(), self.pad())
                    }
                    6 if self.is_ord(&e) => format!("{}.sort()", n),
                    7 => format!("{}.reverse()", n),
                    8 if e == i64t() && self.feat.closures => {
                        let a = self.fresh("c");
                        let b = self.fresh("c");
                        let m = self.rng.range(2, 5);
                        if self.rng.pct(50) {
                            format!("{}.sort_by(({}, {}) => {} % {} < {} % {})", n, a, b, a, m, b, m)
                        } else {
                            format!("{}.retain(({}) => {} % {} != 0)", n, a, a, m)
                        }
                    }
                    9 => {
                        let other = self.bx(&Ty::List(Box::new(e.clone())), 2);
                        format!("{}.extend({})", n, other)
                    }
                    10 => {
                        let x = self.ex(&e, 2);
                        let i = self.bx(&i64t(), 1);
                        self.need("idx");
                        format!("if {n}.len > 0 {{\n{}    {n}[idx({i}, {n}.len)] = {x}\n{}}}", self.pad(), self.pad())
                    }
                    _ => {
                        if self.rng.pct(20) {
                            format!("{}.clear()", n)
                        } else {
                            let x = self.ex(&e, 2);
                            format!("{}.push({})", n, x)
                        }
                    }
                }
            }
            Ty::Map(k, val) => {
                let (k, val) = ((**k).clone(), (**val).clone());
                match self.rng.below(6) {
                    0 | 1 => {
                        let key = self.ex(&k, 1);
                        let x = self.ex(&val, 2);
                        format!("{}[{}] = {}", n, key, x)
                    }
                    2 => {
                        let key = self.bx(&k, 1);
                        format!("_ = {}.remove({})", n, key)
                    }
                    3 if matches!(val, Ty::Int(_)) => {
                        let key = self.ex(&k, 1);
                        let Ty::Int(vk) = val else { unreachable!() };
                        format!("{}.get_or_insert({}, 0) ^= {}", n, key, self.int_lit(vk))
                    }
                    4 => {
                        let key = self.lit(&k);
                        let dv = self.lit(&val);
                        format!("if {n}.contains({key}) {{\n{}    {n}[{key}] = {dv}\n{}}}", self.pad(), self.pad())
                    }
                    _ => {
                        if self.rng.pct(20) {
                            format!("{}.clear()", n)
                        } else {
                            let key = self.ex(&k, 1);
                            let x = self.ex(&val, 2);
                            format!("{}[{}] = {}", n, key, x)
                        }
                    }
                }
            }
            Ty::Set(e) => {
                let e = (**e).clone();
                match self.rng.below(4) {
                    0 | 1 => {
                        let x = self.ex(&e, 1);
                        format!("_ = {}.insert({})", n, x)
                    }
                    2 => {
                        let x = self.bx(&e, 1);
                        format!("_ = {}.remove({})", n, x)
                    }
                    _ => {
                        let x = self.ex(&e, 1);
                        format!("{}.insert({})", n, x)
                    }
                }
            }
            Ty::Arr(e, len) => {
                let e = (**e).clone();
                match self.rng.below(3) {
                    0 if self.is_ord(&e) => format!("{}.sort()", n),
                    1 => format!("{}.reverse()", n),
                    _ => {
                        let x = self.ex(&e, 2);
                        format!("{}[{}] = {}", n, self.rng.below(*len as u64), x)
                    }
                }
            }
            _ => {
                // String
                match self.rng.below(3) {
                    0 => {
                        let c = self.ascii_char_lit();
                        format!("{}.push_char({})", n, c)
                    }
                    1 if self.rng.pct(30) => format!("{}.clear()", n),
                    _ => {
                        let x = self.bx(&Ty::Str, 2);
                        format!("{}.push({})", n, x)
                    }
                }
            }
        };
        self.var_mut(at).excluded = false;
        self.flush_pending();
        for l in line.lines() {
            if l.starts_with(' ') {
                self.out.push_str(l);
                self.out.push('\n');
            } else if l.starts_with('}') {
                self.line(l.trim_start());
            } else {
                self.line(l);
            }
        }
    }

    fn pad(&self) -> String {
        "    ".repeat(self.ind)
    }

    fn is_ord(&self, t: &Ty) -> bool {
        matches!(t, Ty::Int(_) | Ty::Char | Ty::String | Ty::Bool)
    }

    fn s_defer(&mut self, d: u32) {
        // A block with deferred work, left early sometimes.
        self.line("if true {");
        self.ind += 1;
        self.push_scope();
        for _ in 0..self.rng.range(1, 2) {
            if self.f.print && self.rng.pct(50) {
                let k = self.rng.below(100);
                self.line(&format!("defer print(\"deferred {}\")", k));
            } else if self.f.trace {
                let k = self.rng.below(1000);
                self.line(&format!("defer mix(mut t, {})", k));
            }
            let n = self.sub_n();
            for _ in 0..n {
                if self.stmt(d - 1) {
                    break;
                }
            }
        }
        self.pop_scope();
        self.ind -= 1;
        self.line("}");
    }

    fn s_return(&mut self, _d: u32) -> bool {
        // Early, under a condition; or the end of the block.
        let conditional = self.rng.pct(80);
        let ret = self.f.ret.clone();
        let val = match &ret {
            None => String::new(),
            Some(Ty::Res(t, err)) => {
                let (t, err) = ((**t).clone(), *err);
                if self.rng.pct(40) {
                    match err {
                        ErrT::Error => {
                            let m = self.interp(1);
                            format!(" error({})", m)
                        }
                        ErrT::Fail => {
                            let x = self.fail_lit(1);
                            format!(" Err({})", x)
                        }
                        ErrT::App => {
                            let x = self.app_err(1);
                            format!(" Err({})", x)
                        }
                    }
                } else {
                    let x = self.ex(&t, 2);
                    if self.rng.pct(30) {
                        format!(" Ok({})", x)
                    } else {
                        format!(" {}", x)
                    }
                }
            }
            Some(t) => {
                let t = t.clone();
                self.f.may_move += 1;
                let x = self.ex(&t, 2);
                self.f.may_move -= 1;
                format!(" {}", x)
            }
        };
        if conditional {
            let c = self.cond(2);
            self.flush_pending();
            self.line(&format!("if {} {{", c));
            self.line(&format!("    return{}", val));
            self.line("}");
            false
        } else {
            self.flush_pending();
            self.line(&format!("return{}", val));
            true
        }
    }

    fn app_err(&mut self, d: u32) -> String {
        match self.rng.below(3) {
            0 => {
                let f = self.fail_lit(d);
                format!("AppErr.from({})", f)
            }
            1 => {
                let m = self.ex(&Ty::String, d);
                format!("AppErr.Msg({})", m)
            }
            _ => {
                let f = self.fail_lit(d);
                format!("AppErr.Wrapped({})", f)
            }
        }
    }

    fn fail_lit(&mut self, d: u32) -> String {
        match self.rng.below(3) {
            0 => "Fail.Empty".to_string(),
            1 => {
                let x = self.ex(&i64t(), d);
                format!("Fail.Neg({})", x)
            }
            _ => {
                let x = self.ex(&i64t(), d);
                let w = self.ex(&Ty::String, d);
                format!("Fail.Big({}, {})", x, w)
            }
        }
    }

    fn s_break(&mut self, _d: u32) -> bool {
        let kw = if self.rng.pct(50) { "break" } else { "continue" };
        if self.rng.pct(85) {
            let c = self.cond(2);
            self.flush_pending();
            self.line(&format!("if {} {{", c));
            self.line(&format!("    {}", kw));
            self.line("}");
            false
        } else {
            self.line(kw);
            true
        }
    }

    fn s_view(&mut self, d: u32) {
        // A view held in a local while its owner stays unchanged.
        let mut cands = vec![];
        for at in self.readable() {
            let v = self.var(at);
            match &v.ty {
                Ty::String | Ty::List(_) | Ty::Struct(_) => cands.push(at),
                _ => {}
            }
        }
        if cands.is_empty() {
            return self.s_decl(d);
        }
        let at = *self.rng.pick(&cands);
        let v = self.var(at).clone();
        let w = self.fresh("w");
        let (cond, init, ty) = match &v.ty {
            Ty::String => match self.rng.below(3) {
                0 | 1 => (None, format!("{}.trim()", v.name), Ty::Str),
                _ => (Some(format!("{}.len >= 2", v.name)), format!("{}[0..2]", v.name), Ty::Str),
            },
            Ty::List(e) => {
                if self.rng.pct(50) {
                    (Some(format!("{}.len > 0", v.name)), format!("{}[0]", v.name), (**e).clone())
                } else {
                    (Some(format!("{}.len >= 1", v.name)), format!("{}[0..1]", v.name), Ty::Slice(e.clone()))
                }
            }
            Ty::Struct(si) => {
                let fl = self.rng.pick(&self.structs[*si].fields.clone()).clone();
                (None, format!("{}.{}", v.name, fl.name), fl.ty.clone())
            }
            _ => unreachable!(),
        };
        // The slice of a string must fall on characters.
        let cond = match (&v.ty, cond) {
            (Ty::String, Some(_)) => return self.s_decl(d),
            (_, c) => c,
        };
        self.line(&format!("if {} {{", cond.unwrap_or_else(|| "true".to_string())));
        self.ind += 1;
        self.push_scope();
        self.var_mut(at).frozen += 1;
        let annotated = matches!(ty, Ty::Str) && self.rng.pct(50);
        if annotated {
            self.line(&format!("const {}: str = {}", w, init));
        } else {
            self.line(&format!("const {} = {}", w, init));
        }
        self.declare(&w, ty, VK::View);
        let n = self.sub_n();
        self.block(n, d - 1);
        if self.f.trace {
            let wt = self.var(self.find_var(&w).unwrap()).ty.clone();
            let h = self.hash_of(&wt, &w);
            self.line(&format!("mix(mut t, {})", h));
        }
        self.var_mut(at).frozen -= 1;
        self.pop_scope();
        self.ind -= 1;
        self.line("}");
    }

    fn s_closure(&mut self, _d: u32) {
        match self.rng.below(4) {
            0 => {
                // A trailing block that changes the variables around it.
                self.need("rep");
                let n = self.rng.range(0, 3);
                self.line(&format!("rep({}) {{", n));
                self.ind += 1;
                self.push_scope();
                self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: true });
                let old_loops = self.f.loops;
                self.f.loops = 0;
                self.f.no_return += 1;
                self.f.no_hoist += 1;
                let old = self.f.mult;
                self.f.mult = self.f.mult.saturating_mul(3);
                let cnt = self.sub_n();
                for _ in 0..cnt {
                    // Only simple statements: assignments, collection changes.
                    match self.rng.below(3) {
                        0 => self.s_assign(0),
                        1 => self.s_collection(0),
                        _ => self.s_decl(0),
                    }
                }
                self.f.mult = old;
                self.f.no_hoist -= 1;
                self.f.no_return -= 1;
                self.f.loops = old_loops;
                self.f.barriers.pop();
                self.pop_scope();
                self.ind -= 1;
                self.line("}");
            }
            1 => {
                // An owned closure in a local, called later. Sometimes it takes a text or a
                // list with it: the variable moves into the closure.
                let name = self.fresh("cl");
                let movable: Vec<(usize, usize)> = self
                    .readable()
                    .into_iter()
                    .filter(|&at| self.can_move_now(at) && matches!(self.var(at).ty, Ty::String | Ty::List(_)))
                    .collect();
                if !movable.is_empty() && self.rng.pct(40) {
                    let at = *self.rng.pick(&movable);
                    let v = self.var(at).clone();
                    let p = self.fresh("c");
                    let body = match &v.ty {
                        Ty::String => format!("{} +% {}.len", p, v.name),
                        Ty::List(e) if **e == i64t() => format!("if {}.contains({}) {{ 1 }} else {{ {} +% {}.len }}", v.name, p, p, v.name),
                        _ => format!("{} -% {}.len", p, v.name),
                    };
                    self.var_mut(at).moved = true;
                    self.line(&format!("const {} = ({}: i64) => {}", name, p, body));
                    self.declare(&name, Ty::Func(Box::new(i64t()), Box::new(i64t())), VK::Const);
                    return;
                }
                let c = self.closure_lit(2, true);
                self.line(&format!("const {} = {}", name, c));
                self.declare(&name, Ty::Func(Box::new(i64t()), Box::new(i64t())), VK::Const);
            }
            2 => {
                // A list of closures.
                self.need("mkadd");
                let name = self.fresh("fs");
                let a = self.closure_lit(1, true);
                let k = self.rng.range(-3, 3);
                let mut items = vec![format!("mkadd({})", k), a];
                if !self.pures.is_empty() {
                    items.push(self.rng.pick(&self.pures.clone()).clone());
                }
                self.line(&format!("const {}: List<fn(i64): i64> = [{}]", name, items.join(", ")));
                let acc = self.fresh("v");
                let seed = self.int_lit(IntK::I64);
                self.line(&format!("var {}: i64 = {}", acc, seed));
                let s = self.fresh("x");
                self.line(&format!("for {} in {} {{", s, name));
                self.line(&format!("    {} = {}({})", acc, s, acc));
                self.line("}");
                self.declare(&acc, i64t(), VK::Var);
                if self.f.trace {
                    self.need("hu_i64");
                    self.line(&format!("mix(mut t, hu_i64({}))", acc));
                }
            }
            _ => {
                // A generic helper taking a closure.
                if !self.feat.generics {
                    return;
                }
                self.need("countif");
                let et = self.scalar_ty();
                let xs = self.rx(&Ty::Slice(Box::new(et.clone())), 2);
                let p = self.fresh("c");
                self.push_scope();
                self.f.barriers.push(Barrier { scope: self.f.scopes.len() - 1, owned: false, may_change: false });
                self.f.no_hoist += 1;
                self.declare(&p, et.clone(), VK::View);
                let c = self.cond(1);
                self.f.no_hoist -= 1;
                self.f.barriers.pop();
                self.pop_scope();
                let v = self.fresh("v");
                self.flush_pending();
                let ta = format!("<{}>", self.ty_s(&et));
                self.line(&format!("const {}: i64 = countif{}({}, ({}) => {})", v, ta, xs, p, c));
                self.declare(&v, i64t(), VK::Const);
            }
        }
    }

    fn s_shared(&mut self, d: u32) {
        let si = self.rng.below(self.structs.len() as u64) as usize;
        let handles: Vec<(usize, usize)> = self.readable().into_iter().filter(|&at| matches!(self.var(at).ty, Ty::Shared(_))).collect();
        if handles.is_empty() || self.rng.pct(30) {
            let name = self.fresh("h");
            let lit = self.struct_lit(si, 1);
            self.flush_pending();
            self.line(&format!("const {} = shared mut {}", name, lit));
            self.declare(&name, Ty::Shared(si), VK::Const);
            return;
        }
        let at = *self.rng.pick(&handles);
        let v = self.var(at).clone();
        let Ty::Shared(si) = v.ty else { unreachable!() };
        let s = self.structs[si].clone();
        match self.rng.below(4) {
            0 => {
                // Another handle to the same object, changed through it.
                let h2 = self.fresh("h");
                self.line(&format!("const {} = {}", h2, v.name));
                let fl = self.rng.pick(&s.fields).clone();
                self.var_mut(at).excluded = true;
                let e = self.ex(&fl.ty, 1);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                self.line(&format!("{}.{} = {}", h2, fl.name, e));
                self.declare(&h2, Ty::Shared(si), VK::Const);
                if self.f.trace {
                    let x = self.hash_of(&fl.ty, &format!("{}.{}", v.name, fl.name));
                    self.line(&format!("mix(mut t, {})", x));
                    self.line(&format!("mix(mut t, ref_count({}) as u64)", v.name));
                }
            }
            1 => {
                // A weak handle.
                let w = self.fresh("wk");
                self.line(&format!("const {} = weak {}", w, v.name));
                let g = self.fresh("g");
                self.line(&format!("if const {} = {}.get() {{", g, w));
                self.ind += 1;
                self.push_scope();
                self.declare(&g, Ty::Shared(si), VK::Const);
                let n = self.sub_n();
                self.block(n, d.saturating_sub(1));
                self.pop_scope();
                self.ind -= 1;
                self.line("}");
                if self.f.trace {
                    self.line(&format!("mix(mut t, ref_count({}) as u64)", v.name));
                }
            }
            2 if s.bump.is_some() => {
                let x = self.bx(&i64t(), 1);
                self.flush_pending();
                self.line(&format!("{}.{}({})", v.name, s.bump.clone().unwrap(), x));
            }
            _ => {
                let fl = self.rng.pick(&s.fields).clone();
                self.var_mut(at).excluded = true;
                let e = self.ex(&fl.ty, 1);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                self.line(&format!("{}.{} = {}", v.name, fl.name, e));
                if self.f.trace {
                    let others: Vec<String> = self.readable().into_iter().filter(|&a| self.var(a).ty == Ty::Shared(si)).map(|a| self.var(a).name.clone()).collect();
                    let o = self.rng.pick(&others).clone();
                    self.line(&format!("mix(mut t, if same({}, {}) {{ 1 }} else {{ 2 }})", v.name, o));
                }
            }
        }
    }

    fn s_if_const(&mut self, d: u32) {
        self.frozen_head(d, Gen::s_if_const_inner)
    }

    fn s_if_const_inner(&mut self, d: u32) {
        let et = if self.rng.pct(70) { self.scalar_ty() } else { self.rand_ty(1) };
        let et = match et {
            Ty::Opt(e) => *e,
            e => e,
        };
        let o = self.rx(&Ty::Opt(Box::new(et.clone())), 2);
        let x = self.fresh("x");
        self.flush_pending();
        self.line(&format!("if const {} = {} {{", x, o));
        self.ind += 1;
        self.push_scope();
        self.declare(&x, et, VK::View);
        let n = self.sub_n();
        self.block(n, d - 1);
        self.pop_scope();
        self.ind -= 1;
        if self.rng.pct(40) {
            self.line("} else {");
            self.ind += 1;
            let n = self.sub_n();
            self.block(n, d - 1);
            self.ind -= 1;
        }
        self.line("}");
    }

    fn s_result(&mut self, _d: u32) {
        // `?` where the function's error type can take the callee's; `match` and `??` elsewhere.
        let my_err = match &self.f.ret {
            Some(Ty::Res(_, e)) => Some(*e),
            _ => None,
        };
        let cands: Vec<usize> = (0..self.fns.len())
            .filter(|&i| i < self.f.index && !self.fns[i].is_async && self.fns[i].cost * self.f.mult <= BUDGET)
            .filter(|&i| matches!(self.fns[i].ret, Some(Ty::Res(..))))
            .collect();
        if cands.is_empty() || self.f.no_hoist > 0 {
            return;
        }
        let i = *self.rng.pick(&cands);
        let Some(Ty::Res(rt, cerr)) = self.fns[i].ret.clone() else { unreachable!() };
        let call = match self.call_text(i, 2) {
            Some(c) => c,
            None => return,
        };
        self.f.cost += self.fns[i].cost * self.f.mult;
        let v = self.fresh("v");
        let converts = match (my_err, cerr) {
            (Some(ErrT::Error), ErrT::Error | ErrT::Fail) => true,
            (Some(ErrT::Fail), ErrT::Fail) => true,
            (Some(ErrT::App), _) => true,
            _ => false,
        };
        let tys = self.ty_s(&rt);
        self.flush_pending();
        if converts && self.rng.pct(70) {
            self.line(&format!("const {}: {} = {}?", v, tys, call));
            self.declare(&v, (*rt).clone(), VK::Const);
            return;
        }
        match self.rng.below(3) {
            0 => {
                let dflt = self.lit(&rt);
                self.line(&format!("const {}: {} = {} ?? {}", v, tys, call, dflt));
                self.declare(&v, (*rt).clone(), VK::Const);
            }
            _ => {
                self.line(&format!("match {} {{", call));
                let b = self.fresh("b");
                self.ind += 1;
                self.line(&format!("Ok({}) => {{", b));
                self.ind += 1;
                self.push_scope();
                self.declare(&b, (*rt).clone(), VK::View);
                if self.f.trace {
                    let h = self.hash_of(&rt, &b);
                    self.line(&format!("mix(mut t, {})", h));
                }
                self.pop_scope();
                self.ind -= 1;
                self.line("}");
                let e = self.fresh("e");
                self.line(&format!("Err({}) => {{", e));
                let shown = if self.f.print { format!("print(\"failed: {{{}}}\")", e) } else { format!("mix(mut t, hs(\"{{{}}}\"))", e) };
                self.need("hs");
                self.line(&format!("    {}", shown));
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
        }
    }

    fn s_struct(&mut self, d: u32) {
        // A `mut self` method on a struct variable, or a static constructor.
        let cands = self.changeable(&|t| matches!(t, Ty::Struct(_)));
        let cands: Vec<_> = cands.into_iter().filter(|&at| matches!(self.var(at).ty, Ty::Struct(si) if self.structs[si].bump.is_some())).collect();
        if !cands.is_empty() && self.rng.pct(60) {
            let at = *self.rng.pick(&cands);
            let v = self.var(at).clone();
            let Ty::Struct(si) = v.ty else { unreachable!() };
            self.var_mut(at).excluded = true;
            let x = self.bx(&i64t(), 1);
            self.var_mut(at).excluded = false;
            self.flush_pending();
            self.line(&format!("{}.{}({})", v.name, self.structs[si].bump.clone().unwrap(), x));
            return;
        }
        if self.structs.is_empty() {
            return self.s_decl(d);
        }
        let si = self.rng.below(self.structs.len() as u64) as usize;
        let name = self.fresh("v");
        let x = self.bx(&i64t(), 1);
        self.flush_pending();
        let sn = self.structs[si].name.clone();
        self.line(&format!("var {} = {}.make({})", name, sn, x));
        self.declare(&name, Ty::Struct(si), VK::Var);
    }

    fn s_multiline(&mut self, _d: u32) {
        let name = self.fresh("v");
        let a = self.bx(&i64t(), 1);
        let b = self.bx(&Ty::String, 1);
        self.flush_pending();
        self.line(&format!("const {}: String = \"\"\"", name));
        self.ind += 1;
        self.line(&format!("first {{{}}} line", a));
        self.line(&format!("  \"quoted\" {{{}}}", b));
        self.out.push('\n');
        self.line("last \\\"\"\" here");
        self.line("\"\"\"");
        self.ind -= 1;
        self.declare(&name, Ty::String, VK::Const);
    }

    fn s_interface(&mut self, d: u32) {
        let scorers: Vec<usize> = (0..self.structs.len()).filter(|&i| self.structs[i].scorer).collect();
        if scorers.is_empty() {
            return;
        }
        let v = self.fresh("v");
        if self.feat.own_self && self.rng.pct(40) {
            // A box and its copy (a new box), and `take(own self)` through the box and on a
            // value: each moves what it is called on.
            let si = *self.rng.pick(&scorers);
            let lit = self.struct_lit(si, d.min(1));
            let lit2 = self.struct_lit(si, d.min(1));
            self.flush_pending();
            let w = self.fresh("w");
            let x = self.fresh("x");
            self.line(&format!("const {}: Box<any Scorer> = Box.new({})", v, lit));
            self.line(&format!("const {} = {}.copy()", w, v));
            self.line(&format!("const {} = {}", x, lit2));
            if self.f.trace {
                self.need("hu_i64");
                self.line(&format!("mix(mut t, hu_i64({}.score()))", w));
                self.line(&format!("mix(mut t, hu_i64({}.take()))", v));
                self.line(&format!("mix(mut t, hu_i64({}.take()))", x));
                self.line(&format!("mix(mut t, hu_i64({}.take()))", w));
            } else {
                self.line(&format!("_ = {}.take() +% {}.take() +% {}.take()", v, x, w));
            }
            return;
        }
        if self.rng.pct(50) {
            self.need("dynscore");
            let mut items = vec![];
            for _ in 0..self.rng.range(1, 3) {
                let si = *self.rng.pick(&scorers);
                let lit = self.struct_lit(si, d.min(1));
                items.push(format!("Box.new({})", lit));
            }
            self.flush_pending();
            self.line(&format!("const {}: List<Box<any Scorer>> = [{}]", v, items.join(", ")));
            if self.f.trace {
                self.need("hu_i64");
                self.line(&format!("mix(mut t, hu_i64(dynscore({})))", v));
            }
        } else {
            self.need("scoreall");
            let si = *self.rng.pick(&scorers);
            let items: Vec<String> = (0..self.rng.range(1, 3)).map(|_| self.struct_lit(si, 1)).collect();
            self.flush_pending();
            let sn = self.structs[si].name.clone();
            self.line(&format!("const {}: List<{}> = [{}]", v, sn, items.join(", ")));
            if self.f.trace {
                self.need("hu_i64");
                self.line(&format!("mix(mut t, hu_i64(scoreall({})))", v));
            }
        }
        self.declare(&v, Ty::List(Box::new(Ty::String)), VK::Const);
        // Not really a list of strings: excluded from use.
        let at = self.find_var(&v).unwrap();
        self.var_mut(at).moved = true;
    }

    /// Less common forms: tuple bindings, parsing, `?` on an optional, text iterators, sorting
    /// structs, a field's `mut self` method, `assert`, an immutable `shared` value.
    fn s_extra(&mut self, d: u32) {
        match self.rng.below(8) {
            0 => {
                let a = self.fresh("v");
                let b = self.fresh("v");
                let ta = self.scalar_ty();
                let x = self.ex(&ta, 1);
                let x = if self.needs_context(&ta) {
                    self.need("typed");
                    format!("typed<{}>({})", self.ty_s(&ta), x)
                } else {
                    x
                };
                let y = self.ex(&i64t(), 1);
                self.flush_pending();
                self.line(&format!("const ({}, {}) = ({}, {})", a, b, x, y));
                // The first one's type is whatever the literal became: only the second is used.
                self.declare(&b, i64t(), VK::Const);
            }
            1 => {
                let k = *self.rng.pick(&INTS);
                let text = self.rng.pick(&["\"12\"", "\"-7\"", "\"x\"", "\"300\"", "\"\"", "\" 4\"", "\"99999999999999999999\""]).to_string();
                let v = self.fresh("v");
                let dflt = self.int_lit(k);
                self.line(&format!("const {}: {} = {}.parse({}) ?? {}", v, k.name(), k.name(), text, dflt));
                self.declare(&v, Ty::Int(k), VK::Const);
                if self.f.trace {
                    let h = self.hash_of(&Ty::Int(k), &v);
                    self.line(&format!("mix(mut t, {})", h));
                }
            }
            2 if matches!(self.f.ret, Some(Ty::Opt(_))) && self.f.no_hoist == 0 => {
                let et = self.scalar_ty();
                // `?` takes the value out: an owned copy, given its type.
                let ot = Ty::Opt(Box::new(et.clone()));
                let o = self.ex(&ot, 1);
                self.need("typed");
                let v = self.fresh("v");
                self.flush_pending();
                self.line(&format!("const {} = typed<{}>({})?", v, self.ty_s(&ot), o));
                self.declare(&v, et, VK::Const);
            }
            3 if self.feat.strings => {
                let s = self.rx(&Ty::String, 1);
                let v = self.fresh("v");
                let chain = match self.rng.below(4) {
                    0 => format!("{}.split(\",\").count()", paren(&s)),
                    1 => format!("{}.chars().filter((c) => c != 'a').count()", paren(&s)),
                    2 => format!("{}.bytes().map((b) => b as i64).sum()", paren(&s)),
                    _ => format!("{}.lines().count()", paren(&s)),
                };
                self.flush_pending();
                self.line(&format!("const {}: i64 = {}", v, chain));
                self.declare(&v, i64t(), VK::Const);
            }
            4 if !self.structs.is_empty() && self.feat.collections => {
                let si = self.rng.below(self.structs.len() as u64) as usize;
                if !self.structs[si].fields.iter().all(|f| matches!(f.ty, Ty::Int(_) | Ty::Bool | Ty::Char | Ty::String)) {
                    return self.s_decl(d);
                }
                let v = self.fresh("v");
                let n = self.rng.range(1, 4);
                let items: Vec<String> = (0..n).map(|_| self.struct_lit(si, 1)).collect();
                let sn = self.structs[si].name.clone();
                self.flush_pending();
                self.line(&format!("var {}: List<{}> = [{}]", v, sn, items.join(", ")));
                self.line(&format!("{}.sort()", v));
                self.declare(&v, Ty::List(Box::new(Ty::Struct(si))), VK::Var);
                if self.f.trace {
                    let h = self.hash_of(&Ty::List(Box::new(Ty::Struct(si))), &v);
                    self.line(&format!("mix(mut t, {})", h));
                }
            }
            5 => {
                // A `mut self` method on a field of a struct variable.
                let cands = self.changeable(&|t| matches!(t, Ty::Struct(_)));
                let cands: Vec<_> = cands.into_iter().filter(|&at| matches!(self.var(at).ty, Ty::Struct(si) if self.structs[si].fields.iter().any(|f| matches!(f.ty, Ty::Struct(_))))).collect();
                if cands.is_empty() {
                    return self.s_decl(d);
                }
                let at = *self.rng.pick(&cands);
                let v = self.var(at).clone();
                let Ty::Struct(si) = v.ty else { unreachable!() };
                let fl = self.structs[si].fields.iter().find(|f| matches!(f.ty, Ty::Struct(_))).unwrap().clone();
                let Ty::Struct(fi) = fl.ty else { unreachable!() };
                let bump = self.structs[fi].bump.clone().unwrap();
                self.var_mut(at).excluded = true;
                let k = self.bx(&i64t(), 1);
                self.var_mut(at).excluded = false;
                self.flush_pending();
                self.line(&format!("{}.{}.{}({})", v.name, fl.name, bump, k));
            }
            6 => {
                self.f.no_hoist += 1;
                let c = self.cond(1);
                self.f.no_hoist -= 1;
                // Always true: a condition or its negation.
                self.line(&format!("assert ({}) || !({})", c, c));
            }
            _ if !self.structs.is_empty() => {
                let si = self.rng.below(self.structs.len() as u64) as usize;
                let h = self.fresh("h");
                let lit = self.struct_lit(si, 1);
                self.flush_pending();
                self.line(&format!("const {} = shared {}", h, lit));
                let h2 = self.fresh("h");
                self.line(&format!("const {} = {}", h2, h));
                if self.f.trace {
                    self.line(&format!("mix(mut t, ref_count({}) as u64)", h));
                    self.need("hs");
                    self.line(&format!("mix(mut t, hs(\"{{{}}}\"))", h2));
                }
            }
            _ => self.s_decl(d),
        }
    }

    /// A bug at the end of `main`, which debug and `--checked` builds must stop at with the same
    /// message. The values come from a function, so the C compiler cannot see them.
    fn trap_stmt(&mut self) {
        self.line("// expects a trap");
        let k = *self.rng.pick(&INTS);
        let t = k.name();
        let (a, b, op) = match self.rng.below(9) {
            0 => (k.max().to_string(), "1".to_string(), "+"),
            1 if k.signed() => (lit_text(k.min()), "1".to_string(), "-"),
            1 => ("0".to_string(), "1".to_string(), "-"),
            2 => (k.max().to_string(), "2".to_string(), "*"),
            3 => ("7".to_string(), "0".to_string(), "/"),
            4 => ("7".to_string(), "0".to_string(), "%"),
            5 if k.signed() => (lit_text(k.min()), "-1".to_string(), "/"),
            6 => ("1".to_string(), k.bits().to_string(), "<<"),
            7 => {
                self.line("const xs: List<i64> = [1, 2, 3]");
                let i = self.rng.range(3, 9);
                self.line(&format!("print(xs[ident({})])", i));
                self.need("ident");
                return;
            }
            _ => {
                let v = self.rng.range(300, 70000);
                self.line(&format!("const big: i64 = ident({})", v));
                self.line("print(big as u8)");
                self.need("ident");
                return;
            }
        };
        let b = if b.starts_with('-') { format!("({})", b) } else { b };
        self.line(&format!("const a: {} = {}", t, a));
        self.line(&format!("const b: {} = {}", t, b));
        self.line(&format!("print(trap_op_{}(a, b))", t));
        let f = format!("fn trap_op_{t}(a: {t}, b: {t}): {t} {{\n    return a {op} b\n}}\n");
        if self.helpers.insert(format!("trap_op_{}", t)) {
            self.helper_src.push_str(&f);
            self.helper_src.push('\n');
        }
    }

    /// A mutex that spawned closures change, and its value read back once they finish.
    fn s_mutex(&mut self, d: u32) {
        if self.feat.sync_types && self.rng.pct(50) {
            return self.s_sync_type(d);
        }
        let m = self.fresh("mx");
        let start = self.int_lit(IntK::I64);
        self.line(&format!("const {}: Mutex<i64> = Mutex.new({})", m, start));
        let other = if self.feat.two_locks {
            let o = self.fresh("mx");
            let k = self.rng.range(0, 9);
            self.line(&format!("const {}: Mutex<i64> = Mutex.new({})", o, k));
            Some(o)
        } else {
            None
        };
        let n = self.rng.range(1, 3);
        let mut tasks = vec![];
        // One operator for all the threads, so the result does not depend on their order.
        let op = *self.rng.pick(&["^=", "|=", "&="]);
        for _ in 0..n {
            let tk = self.fresh("tk");
            let k = self.rng.range(-5, 5);

            let body = match (&other, self.rng.below(2)) {
                // Two different mutexes in one statement.
                (Some(o), 0) => format!("{}.lock() {} {}.lock()", m, op, o),
                _ => format!("{}.lock() {} {}", m, op, k),
            };
            self.line(&format!("const {} = spawn(() => {{", tk));
            self.line(&format!("    {}", body));
            self.line("})");
            tasks.push(tk);
        }
        for tk in tasks {
            if self.f.is_async {
                self.line(&format!("await {}", tk));
            } else {
                self.line(&format!("{}.wait()", tk));
            }
        }
        let v = self.fresh("v");
        self.line(&format!("const {}: i64 = {}.lock()", v, m));
        self.declare(&v, i64t(), VK::Const);
        let _ = v;
    }

    /// Mixes an `i64` into the trace, or prints it in `main`.
    fn emit_i64(&mut self, e: &str) {
        if self.f.trace {
            self.need("hu_i64");
            self.line(&format!("mix(mut t, hu_i64({}))", e));
        } else if self.f.print {
            self.line(&format!("print({})", e));
        }
    }

    /// Waits for spawned tasks, by `await` in async code and `wait()` elsewhere.
    fn join_tasks(&mut self, tasks: Vec<String>) {
        for tk in tasks {
            if self.f.is_async {
                self.line(&format!("await {}", tk));
            } else {
                self.line(&format!("{}.wait()", tk));
            }
        }
    }

    /// An `RwLock` or an `Atomic` that spawned closures change in ways whose result does not
    /// depend on their order, read back once they finish.
    fn s_sync_type(&mut self, _d: u32) {
        let n = self.rng.range(1, 3);
        let mut tasks = vec![];
        if self.rng.pct(50) {
            let l = self.fresh("rw");
            let start = self.int_lit(IntK::I64);
            self.line(&format!("const {}: RwLock<i64> = RwLock.new({})", l, start));
            let op = *self.rng.pick(&["^=", "|=", "&="]);
            for _ in 0..n {
                let tk = self.fresh("tk");
                let k = self.rng.range(-5, 5);
                self.line(&format!("const {} = spawn(() => {{", tk));
                // A read in a statement of its own, then a change.
                self.line(&format!("    const seen = {}.read()", l));
                self.line(&format!("    {}.write() {} {}", l, op, k));
                self.line("    return seen != 0");
                self.line("})");
                tasks.push(tk);
            }
            for tk in tasks {
                if self.f.is_async {
                    self.line(&format!("_ = await {}", tk));
                } else {
                    self.line(&format!("_ = {}.wait()", tk));
                }
            }
            let v = self.fresh("v");
            self.line(&format!("const {}: i64 = {}.read()", v, l));
            self.declare(&v, i64t(), VK::Const);
            return;
        }
        let a = self.fresh("at");
        // Small, so that adding to it never overflows.
        let start = self.rng.range(-50, 50);
        self.line(&format!("const {}: Atomic<i64> = Atomic.new({})", a, lit_text(start as i128)));
        let kind = self.rng.below(4);
        for _ in 0..n {
            let tk = self.fresh("tk");
            let k = self.rng.range(-9, 9);
            self.line(&format!("const {} = spawn(() => {{", tk));
            match kind {
                0 => self.line(&format!("    _ = {}.fetch_add({})", a, lit_text(k as i128))),
                1 => self.line(&format!("    _ = {}.fetch_max({})", a, lit_text(k as i128))),
                2 => self.line(&format!("    _ = {}.fetch_min({})", a, lit_text(k as i128))),
                _ => {
                    // A loop of `compare_exchange` that applies `^ k` once, whatever the others do.
                    self.line(&format!("    var seen = {}.load()", a));
                    self.line(&format!("    while !{}.compare_exchange(seen, seen ^ {}) {{", a, lit_text(k as i128)));
                    self.line(&format!("        seen = {}.load()", a));
                    self.line("    }");
                }
            }
            self.line("})");
            tasks.push(tk);
        }
        self.join_tasks(tasks);
        let v = self.fresh("v");
        if self.rng.pct(30) {
            self.line(&format!("const {}: i64 = {}.swap(0)", v, a));
        } else {
            self.line(&format!("const {}: i64 = {}.load()", v, a));
        }
        self.declare(&v, i64t(), VK::Const);
        self.emit_i64(&v);
    }

    /// `select`. In async code: receives on channels filled before it, a timer, and an async
    /// call, arranged so that which arm wins never depends on timing; then what is left in each
    /// channel, which shows that a losing receive gave its value back. Outside async code, a
    /// blocking `select` in `main` or in a spawned closure.
    fn s_select(&mut self, _d: u32) {
        self.uses_time = true;
        let nch = self.rng.range(1, 3) as usize;
        let mut chans = vec![];
        // The values waiting in each channel.
        let mut waiting = vec![];
        for _ in 0..nch {
            let c = self.fresh("ch");
            self.line(&format!("const {} = Channel<i64>.new()", c));
            let k = self.rng.range(0, 2);
            for _ in 0..k {
                let v = self.rng.range(-99, 99);
                self.line(&format!("{}.send({})", c, lit_text(v as i128)));
            }
            chans.push(c);
            waiting.push(k);
        }
        if !self.f.is_async {
            let filled = waiting.iter().any(|&k| k > 0);
            return self.s_select_blocking(chans, filled);
        }
        if self.rng.pct(25) {
            // A receive with a time limit: a value waiting, or the timeout at once.
            let c = chans[0].clone();
            let ms = self.rng.range(0, 2);
            let r = self.fresh("r");
            self.line(&format!("const {} = match await {}.receive_timeout({}) {{", r, c, ms));
            self.line("    Ok(v) => v ?? -2,");
            self.line("    Err(_) => -3,");
            self.line("}");
            self.emit_i64(&r);
            // It took the value waiting, if there was one.
            if waiting[0] > 0 {
                waiting[0] -= 1;
            }
        }
        // Whether a receive below can win: without one, the select needs a timer or a call, or
        // it waits forever.
        let filled = waiting.iter().any(|&k| k > 0);
        // The arms, in a random order.
        let mut arms: Vec<String> = vec![];
        for c in &chans {
            let v = self.fresh("v");
            let k = self.rng.range(-9, 9);
            let body = self.arm_body(&format!("{} ?? {}", v, lit_text(k as i128)));
            arms.push(format!("const {} = await {}.receive() => {}", v, c, body));
            if self.rng.pct(20) {
                // A second receive on the same channel.
                let v2 = self.fresh("v");
                let body = self.arm_body(&format!("{} ?? 0", v2));
                arms.push(format!("const {} = await {}.receive() => {}", v2, c, body));
            }
        }
        // A timer and an async call never race each other: a timer wins only when no channel
        // had a value, and an async call only when there is neither.
        let cands: Vec<usize> = (0..self.fns.len()).filter(|&i| i < self.f.index && self.fns[i].is_async && self.fns[i].ret.is_some() && self.fns[i].cost * self.f.mult <= BUDGET).collect();
        let call = if (!filled || self.rng.pct(50)) && !cands.is_empty() && self.rng.pct(60) {
            let i = *self.rng.pick(&cands);
            self.call_text(i, 2).map(|c| (i, c))
        } else {
            None
        };
        if let Some((i, c)) = call {
            self.f.cost += self.fns[i].cost * self.f.mult;
            self.flush_pending();
            let rt = self.fns[i].ret.clone().unwrap();
            let v = self.fresh("v");
            let h = self.hash_of(&rt, &v);
            let body = if self.f.trace { format!("mix(mut t, {})", h) } else { format!("print({})", h) };
            arms.push(format!("const {} = await {} => {}", v, c, body));
        } else if !filled || self.rng.pct(50) {
            let ms = self.rng.range(0, 3);
            let k = self.rng.range(-9, 9);
            let body = self.arm_body(&lit_text(k as i128));
            arms.push(format!("await time.sleep({}) => {}", ms, body));
        }
        self.rng.shuffle(&mut arms);
        self.line("select {");
        for a in arms {
            self.line(&format!("    {}", a));
        }
        self.line("}");
        for c in chans {
            self.emit_i64(&format!("{}.try_receive() ?? -1", c));
        }
    }

    /// The body of a `select` arm that records `e`.
    fn arm_body(&mut self, e: &str) -> String {
        if self.f.trace {
            self.need("hu_i64");
            format!("mix(mut t, hu_i64({}))", e)
        } else if self.f.print {
            format!("print({})", e)
        } else {
            "{}".to_string()
        }
    }

    fn s_select_blocking(&mut self, chans: Vec<String>, filled: bool) {
        if self.rng.pct(50) || !filled {
            // In a spawned closure, with a value sent once it waits, and a time limit that is
            // never reached.
            let c = chans[0].clone();
            let tk = self.fresh("tk");
            let k = self.rng.range(-9, 9);
            self.line(&format!("const {} = spawn(() => {{", tk));
            self.line("    select {");
            for (i, ch) in chans.iter().enumerate() {
                self.line(&format!("        const v = {}.receive_blocking() => return (v ?? -1) + {}", ch, i));
            }
            self.line("        time.sleep_blocking(600000) => return -2");
            self.line("    }");
            self.line("    return -3");
            self.line("})");
            self.line(&format!("{}.send({})", c, lit_text(k as i128)));
            let v = self.fresh("v");
            if self.f.is_async {
                self.line(&format!("const {}: i64 = await {}", v, tk));
            } else {
                self.line(&format!("const {}: i64 = {}.wait()", v, tk));
            }
            self.declare(&v, i64t(), VK::Const);
            self.emit_i64(&v);
        } else {
            // In `main`: a channel that has a value wins, the first written if several do.
            self.line("select {");
            for c in &chans {
                let v = self.fresh("v");
                self.line(&format!("    const {} = {}.receive_blocking() => print({} ?? -1)", v, c, v));
            }
            if self.rng.pct(50) {
                self.line("    time.sleep_blocking(600000) => print(-2)");
            }
            self.line("}");
        }
        for c in chans {
            if self.rng.pct(30) {
                let r = self.fresh("r");
                self.line(&format!("const {} = match {}.receive_timeout_blocking(0) {{", r, c));
                self.line("    Ok(v) => v ?? -2,");
                self.line("    Err(_) => -3,");
                self.line("}");
                self.emit_i64(&r);
            } else {
                self.emit_i64(&format!("{}.try_receive() ?? -1", c));
            }
        }
    }

    fn s_await(&mut self, _d: u32) {
        let cands: Vec<usize> = (0..self.fns.len()).filter(|&i| i < self.f.index && self.fns[i].is_async && self.fns[i].cost * self.f.mult <= BUDGET).collect();
        if self.feat.spawn && (cands.is_empty() || self.rng.pct(30)) && !self.pures.is_empty() {
            let p = self.rng.pick(&self.pures.clone()).clone();
            let x = self.int_lit(IntK::I64);
            let tk = self.fresh("tk");
            self.line(&format!("const {} = spawn(() => {}({}))", tk, p, x));
            if self.f.trace {
                self.need("hu_i64");
                self.line(&format!("mix(mut t, hu_i64(await {}))", tk));
            } else {
                self.line(&format!("print(await {})", tk));
            }
            return;
        }
        if self.rng.pct(20) {
            // An async closure, called and waited for.
            let ac = self.fresh("ac");
            let p = self.fresh("c");
            let k = self.rng.range(-9, 9);
            self.line(&format!("const {} = async ({}: i64) => {} *% {}", ac, p, p, k));
            let x = self.int_lit(IntK::I64);
            self.need("hu_i64");
            if self.f.trace {
                self.line(&format!("mix(mut t, hu_i64(await {}({})))", ac, x));
            }
            return;
        }
        if cands.is_empty() {
            return;
        }
        let i = *self.rng.pick(&cands);
        let call = match self.call_text(i, 2) {
            Some(c) => c,
            None => return,
        };
        self.f.cost += self.fns[i].cost * self.f.mult;
        let ret = self.fns[i].ret.clone();
        self.flush_pending();
        let tk = self.fresh("tk");
        self.line(&format!("const {} = {}", tk, call));
        // Cancelled before it ever runs: it frees what it was given and does nothing else.
        if self.rng.pct(15) {
            self.line(&format!("{}.cancel()", tk));
            return;
        }
        match ret {
            Some(rt) => {
                let v = self.fresh("v");
                let tys = self.ty_s(&rt);
                self.line(&format!("const {}: {} = await {}", v, tys, tk));
                self.declare(&v, rt.clone(), VK::Const);
                if self.f.trace {
                    let h = self.hash_of(&rt, &v);
                    self.line(&format!("mix(mut t, {})", h));
                }
            }
            None => self.line(&format!("await {}", tk)),
        }
    }

    // ---------- items ----------

    fn gen_types(&mut self) {
        let ns = if self.feat.structs { self.rng.range(1, 4) } else { 0 };
        for i in 0..ns {
            let mut fields = vec![];
            let nf = self.rng.range(1, 4);
            let scorer = self.feat.interfaces && self.rng.pct(60);
            for j in 0..nf {
                let ty = if self.rng.pct(70) {
                    self.scalar_ty()
                } else {
                    match self.rng.below(7) {
                        0 if self.feat.collections => Ty::List(Box::new(i64t())),
                        1 if i > 0 && self.rng.pct(50) => Ty::Struct(self.rng.below(i as u64) as usize),
                        2 => Ty::Opt(Box::new(i64t())),
                        3 if self.feat.collections && self.feat.strings => Ty::List(Box::new(Ty::String)),
                        4 if self.feat.strings => Ty::Opt(Box::new(Ty::String)),
                        5 if self.feat.maps && self.feat.strings => Ty::Map(Box::new(Ty::String), Box::new(i64t())),
                        _ => Ty::Int(self.int_kind()),
                    }
                };
                let default = if self.rng.pct(30) && matches!(ty, Ty::Int(_) | Ty::Bool | Ty::String) { Some(self.lit(&ty)) } else { None };
                fields.push(Field { name: format!("f{}", j), ty, default });
            }
            // Every struct has an `i64` field for `bump`.
            fields.push(Field { name: "n".to_string(), ty: i64t(), default: if self.rng.pct(50) { Some("0".into()) } else { None } });
            self.structs.push(SDef {
                name: format!("S{}", i),
                fields,
                plain: false,
                display: self.rng.pct(30),
                scorer,
                methods: vec![],
                bump: Some("bump".to_string()),
                drop: self.feat.drops && self.rng.pct(50),
            });
            // A struct with `drop` is owned, whatever its fields.
            let plain = {
                let s = &self.structs[i as usize];
                !s.drop && s.fields.iter().all(|f| self.is_plain(&f.ty))
            };
            self.structs[i as usize].plain = plain;
            self.has_scorer |= scorer;
        }
        let ne = if self.feat.enums { self.rng.range(1, 3) } else { 0 };
        for i in 0..ne {
            let nv = self.rng.range(1, 4);
            let mut variants = vec![];
            for j in 0..nv {
                let nf = if j == 0 { 0 } else { self.rng.range(0, 2) };
                let mut fs = vec![];
                for k in 0..nf {
                    let t = self.scalar_ty();
                    fs.push((format!("p{}", k), t));
                }
                variants.push((format!("V{}", j), fs));
            }
            self.enums.push(EDef { name: format!("E{}", i), variants, plain: false });
            let plain = self.enums[i as usize].variants.iter().all(|v| v.1.iter().all(|f| self.is_plain(&f.1)));
            self.enums[i as usize].plain = plain;
        }
    }

    fn emit_types(&mut self) {
        // The trace.
        self.out.push_str("struct Trace {\n    h: u64\n    n: i64\n}\n\n");
        self.out.push_str("fn mix(mut t: Trace, v: u64) {\n    t.h = (t.h ^ v) *% 1099511628211\n    t.n += 1\n}\n\n");
        if self.has_scorer {
            if self.feat.own_self {
                self.out.push_str("interface Scorer {\n    fn score(self): i64\n    fn take(own self): i64\n}\n\n");
            } else {
                self.out.push_str("interface Scorer {\n    fn score(self): i64\n}\n\n");
            }
        }
        for si in 0..self.structs.len() {
            let s = self.structs[si].clone();
            let mut impls = vec![];
            if s.scorer {
                impls.push("Scorer");
            }
            if s.display {
                impls.push("Display");
            }
            let im = if impls.is_empty() { String::new() } else { format!(" implements {}", impls.join(", ")) };
            let mut body = String::new();
            let _ = writeln!(body, "struct {}{} {{", s.name, im);
            for f in &s.fields {
                match &f.default {
                    Some(dv) => {
                        let _ = writeln!(body, "    {}: {} = {}", f.name, self.ty_s(&f.ty), dv);
                    }
                    None => {
                        let _ = writeln!(body, "    {}: {}", f.name, self.ty_s(&f.ty));
                    }
                }
            }
            // Methods: an `i64` from the fields, `bump`, a static `make`, and the interfaces'.
            self.f = Fctx { scopes: vec![vec![]], mult: 1, no_hoist: 1, no_return: 1, no_methods: true, ..Default::default() };
            self.declare("self", Ty::Struct(si), VK::View);
            let m = "m0".to_string();
            let e = self.bx(&i64t(), 2);
            let _ = writeln!(body, "\n    fn {}(self): i64 {{\n        return {}\n    }}", m, e);
            self.structs[si].methods.push(m);
            let _ = writeln!(body, "\n    fn bump(mut self, k: i64) {{\n        self.n = self.n ^ k\n    }}");
            self.f = Fctx { scopes: vec![vec![]], mult: 1, no_hoist: 1, no_return: 1, no_methods: true, ..Default::default() };
            self.declare("k", i64t(), VK::Const);
            let lit = self.struct_lit(si, 1);
            let lit = lit.replacen("n: ", "n: k +% 0 +% ", 1);
            let lit = if lit.contains("n: ") { lit } else { lit };
            let _ = writeln!(body, "\n    fn make(k: i64): {} {{\n        return {}\n    }}", s.name, lit);
            if s.scorer {
                self.f = Fctx { scopes: vec![vec![]], mult: 1, no_hoist: 1, no_return: 1, no_methods: true, ..Default::default() };
                self.declare("self", Ty::Struct(si), VK::View);
                let e = self.bx(&i64t(), 2);
                let _ = writeln!(body, "\n    fn score(self): i64 {{\n        return {}\n    }}", e);
                if self.feat.own_self {
                    // Takes the value, which ends (and is dropped) when it returns.
                    let _ = writeln!(body, "\n    fn take(own self): i64 {{\n        return self.score() +% self.n\n    }}");
                }
            }
            if s.display {
                let parts: Vec<String> = s.fields.iter().map(|f| format!("{{self.{}}}", f.name)).collect();
                let _ = writeln!(body, "\n    fn display(self): String {{\n        return \"<{}>\"\n    }}", parts.join("|"));
            }
            // `drop` changes the value it ends, and `copy` builds a new one field by field, so
            // the struct can still be copied wherever the generator copies values.
            if s.drop {
                let _ = writeln!(body, "\n    fn drop(mut self) {{\n        self.n = self.n ^ 1\n    }}");
                let parts: Vec<String> = s
                    .fields
                    .iter()
                    .map(|f| if self.is_plain(&f.ty) { format!("{}: self.{}", f.name, f.name) } else { format!("{}: self.{}.copy()", f.name, f.name) })
                    .collect();
                let _ = writeln!(body, "\n    fn copy(self): {} {{\n        return {} {{ {} }}\n    }}", s.name, s.name, parts.join(", "));
            }
            body.push_str("}\n\n");
            self.out.push_str(&body);
        }
        for e in self.enums.clone() {
            let mut body = format!("enum {} {{\n", e.name);
            for (vn, fs) in &e.variants {
                if fs.is_empty() {
                    let _ = writeln!(body, "    {}", vn);
                } else {
                    let parts: Vec<String> = fs.iter().map(|(n, t)| format!("{}: {}", n, self.ty_s(t))).collect();
                    let _ = writeln!(body, "    {}({})", vn, parts.join(", "));
                }
            }
            body.push_str("}\n\n");
            self.out.push_str(&body);
        }
        // The generic enum and struct, always declared.
        self.out.push_str("enum Wrap<T> {\n    Val(v: T)\n    Two(a: T, b: T)\n    Nothing\n\n    fn count(self): i64 {\n        return match self {\n            Val(_) => 1,\n            Two(_, _) => 2,\n            Nothing => 0,\n        }\n    }\n}\n\n");
        self.out.push_str("struct Cell<T> {\n    v: T\n    n: i64\n\n    fn get(self): T {\n        return self.v.copy()\n    }\n}\n\n");
        if self.feat.results {
            self.out.push_str("enum Fail implements Display {\n    Empty\n    Neg(v: i64)\n    Big(v: i64, why: String)\n\n    fn display(self): String {\n        return match self {\n            Empty => \"empty\",\n            Neg(v) => \"negative {v}\",\n            Big(v, w) => \"big {v}: {w}\",\n        }\n    }\n}\n\n");
            self.out.push_str("enum AppErr implements Display {\n    Wrapped(f: Fail)\n    Msg(m: String)\n\n    fn from(own e: Fail): AppErr {\n        return AppErr.Wrapped(e)\n    }\n\n    fn from(own e: Error): AppErr {\n        return AppErr.Msg(e.message)\n    }\n\n    fn display(self): String {\n        return match self {\n            Wrapped(f) => \"wrapped {f}\",\n            Msg(m) => m.copy(),\n        }\n    }\n}\n\n");
        }
    }

    fn gen_pures(&mut self) {
        let n = self.rng.range(1, 3);
        for i in 0..n {
            let name = format!("pure{}", i);
            self.f = Fctx { scopes: vec![vec![]], mult: 1, no_hoist: 1, no_return: 1, no_methods: true, ..Default::default() };
            self.declare("x", i64t(), VK::Const);
            let e = self.bx(&i64t(), 3);
            self.out.push_str(&format!("fn {}(x: i64): i64 {{\n    return {}\n}}\n\n", name, e));
            self.pures.push(name);
        }
        self.f = Fctx { scopes: vec![vec![]], mult: 1, no_hoist: 1, no_return: 1, no_methods: true, ..Default::default() };
        self.declare("n", i64t(), VK::Const);
        self.declare("acc", i64t(), VK::Const);
        let e = self.bx(&i64t(), 2);
        self.out.push_str(&format!(
            "fn rec(n: i64, acc: i64): i64 {{\n    if n <= 0 {{\n        return acc\n    }}\n    return rec(n - 1, (acc *% 31) ^ {})\n}}\n\n",
            e
        ));
    }

    fn ret_ty(&mut self) -> Option<Ty> {
        match self.rng.below(10) {
            0 => None,
            1 | 2 if self.feat.results => {
                let t = self.rand_ty(1);
                let t = if matches!(t, Ty::Shared(_)) { i64t() } else { t };
                let e = *self.rng.pick(&[ErrT::Error, ErrT::Error, ErrT::Fail, ErrT::App]);
                // `Result<T, T>` needs explicit `Ok` and `Err`; the error types are not values here.
                Some(Ty::Res(Box::new(t), e))
            }
            _ => Some(self.rand_ty(2)),
        }
    }

    fn gen_fn(&mut self, index: usize, is_async: bool) {
        let np = self.rng.range(0, 3);
        let mut params = vec![];
        for j in 0..np {
            let ty = self.rand_ty(2);
            let mode = if is_async {
                if self.is_plain(&ty) || self.rng.pct(50) {
                    Mode::Read
                } else {
                    Mode::Own
                }
            } else {
                match self.rng.below(6) {
                    0 if !matches!(ty, Ty::Shared(_)) => Mode::Mut,
                    1 if !self.is_plain(&ty) => Mode::Own,
                    _ => Mode::Read,
                }
            };
            // Read-only text and lists are often taken as views.
            let ty = match (&ty, mode) {
                (Ty::String, Mode::Read) if self.rng.pct(60) => Ty::Str,
                (Ty::List(e), Mode::Read) if self.rng.pct(50) && !is_async => Ty::Slice(e.clone()),
                _ => ty,
            };
            // An async function cannot take views of views.
            params.push(Param { name: format!("p{}", j), ty, mode });
        }
        let ret = self.ret_ty();
        let name = if is_async { format!("af{}", index) } else { format!("f{}", index) };
        self.fns.push(FSig { name: name.clone(), params: params.clone(), ret: ret.clone(), trace: !is_async, cost: 1, is_async });
        self.f = Fctx { scopes: vec![vec![]], mult: 1, ret: ret.clone(), trace: !is_async, print: false, index, is_async, ..Default::default() };
        if is_async {
            // An async function keeps its own trace.
            self.f.trace = true;
        }
        let mut sig = vec![];
        if !is_async {
            sig.push("mut t: Trace".to_string());
            self.declare("t", Ty::Struct(usize::MAX), VK::MutParam);
        }
        for p in &params {
            let m = match p.mode {
                Mode::Read => "",
                Mode::Mut => "mut ",
                Mode::Own => "own ",
            };
            sig.push(format!("{}{}: {}", m, p.name, self.ty_s(&p.ty)));
            let kind = match p.mode {
                Mode::Read => {
                    if self.is_plain(&p.ty) {
                        VK::Const
                    } else {
                        VK::View
                    }
                }
                Mode::Mut => VK::MutParam,
                Mode::Own => VK::Var,
            };
            self.declare(&p.name, p.ty.clone(), kind);
        }
        let rs = match &ret {
            Some(t) => format!(": {}", self.ty_s(t)),
            None => String::new(),
        };
        let kw = if is_async { "async fn" } else { "fn" };
        self.out.push_str(&format!("{} {}({}){} {{\n", kw, name, sig.join(", "), rs));
        self.ind = 1;
        if is_async {
            self.line("var t = Trace { h: 7, n: 0 }");
            self.declare("t", Ty::Struct(usize::MAX), VK::Var);
        }
        let n = self.rng.range(2, 7) as u32;
        let depth = self.rng.range(1, 3) as u32;
        self.push_scope();
        let mut ended = false;
        for _ in 0..n {
            if self.stmt(depth) {
                ended = true;
                break;
            }
        }
        if !ended {
            // End with a return of the right type.
            if is_async {
                self.need("hu_i64");
            }
            match &ret {
                None => {}
                Some(_) => {
                    self.f.no_return = 0;
                    loop {
                        if self.s_return(0) {
                            break;
                        }
                    }
                }
            }
        }
        self.pop_scope();
        self.ind = 0;
        self.out.push_str("}\n\n");
        let cost = self.f.cost + 50;
        self.fns[index].cost = cost;
    }

    fn gen_main(&mut self) {
        let index = self.fns.len();
        let async_main = self.uses_async;
        let result_main = !async_main && self.feat.results && self.rng.pct(30);
        let ret = if result_main { Some(Ty::Res(Box::new(Ty::Tuple(vec![])), ErrT::Error)) } else { None };
        self.f = Fctx { scopes: vec![vec![]], mult: 1, trace: true, print: true, index, is_async: async_main, ret, ..Default::default() };
        self.f.no_return = 1;
        let hdr = match (async_main, result_main) {
            (true, _) => "async fn main() {",
            (_, true) => "fn main(): Result<void> {",
            _ => "fn main() {",
        };
        self.out.push_str(hdr);
        self.out.push('\n');
        self.ind = 1;
        self.line("var t = Trace { h: 1469598103934665603, n: 0 }");
        self.declare("t", Ty::Struct(usize::MAX), VK::Var);
        self.push_scope();
        // Each function at least once, then random statements.
        for i in 0..self.fns.len() {
            let sig = self.fns[i].clone();
            if sig.is_async {
                if !async_main {
                    continue;
                }
                let call = self.call_text(i, 2).unwrap();
                self.flush_pending();
                match &sig.ret {
                    Some(_) => self.line(&format!("print(await {})", call)),
                    None => self.line(&format!("await {}", call)),
                }
                continue;
            }
            let call = self.call_text(i, 2).unwrap();
            self.flush_pending();
            match &sig.ret {
                None => self.line(&call),
                Some(Ty::Res(..)) => {
                    if result_main && self.rng.pct(30) && matches!(sig.ret, Some(Ty::Res(_, ErrT::Error | ErrT::Fail))) {
                        self.line(&format!("print({}?)", call));
                    } else {
                        let e = self.fresh("e");
                        let v = self.fresh("v");
                        self.line(&format!("match {} {{", call));
                        self.line(&format!("    Ok({}) => print(\"ok {{{}}}\"),", v, v));
                        self.line(&format!("    Err({}) => print(\"error {{{}}}\"),", e, e));
                        self.line("}");
                    }
                }
                Some(_) => self.line(&format!("print({})", call)),
            }
        }
        self.ind = 1;
        let n = self.rng.range(1, 5) as u32;
        for _ in 0..n {
            if self.stmt(2) {
                break;
            }
        }
        self.pop_scope();
        self.line("print(\"trace {t.h} {t.n}\")");
        if self.feat.trap {
            self.trap_stmt();
        }
        self.ind = 0;
        self.out.push_str("}\n");
    }

    pub fn generate(mut self, seed: u64) -> String {
        self.gen_types();
        let mut items = String::new();
        let _ = writeln!(items, "// uni-fuzz seed {}", seed);
        let feats: Vec<&str> = FEATURE_NAMES.iter().copied().filter(|n| self.feature(n)).collect();
        let _ = writeln!(items, "// features: {}", feats.join(" "));
        self.emit_types();
        self.gen_pures();
        let nf = self.rng.range(2, 7) as usize;
        let mut ai = 0;
        for i in 0..nf {
            let is_async = self.feat.asyncs && self.rng.pct(30);
            if is_async {
                self.uses_async = true;
                ai += 1;
            }
            self.gen_fn(i, is_async);
        }
        let _ = ai;
        if self.feat.asyncs {
            self.uses_async = true;
        }
        self.gen_main();
        if self.feat.tests {
            self.gen_tests();
        }
        let mut head = items;
        if self.uses_math {
            head.push_str("import math\n");
        }
        if self.uses_time {
            head.push_str("import time\n");
        }
        head.push('\n');
        head.push_str(&self.out);
        if !self.helper_src.is_empty() {
            head.push('\n');
            head.push_str(&self.helper_src);
        }
        // One blank line at the end at most.
        while head.ends_with("\n\n") {
            head.pop();
        }
        if self.feat.docs {
            head = self.add_docs(&head);
        }
        head
    }

    /// Documentation comments: `//!` for the module, `///` before some items, methods, fields
    /// and variants, some of several lines, some with Markdown.
    fn add_docs(&mut self, src: &str) -> String {
        const WORDS: &[&str] = &[
            "the", "value", "of", "a", "`list`", "*each*", "trace", "is", "kept", "**bold**", "and", "[link](https://example.com)", "é", "—", "x < y", "a_b", "#",
            "{braces}", "\\", "\"quoted\"",
        ];
        let doc = |rng: &mut Rng, out: &mut String, indent: &str, marker: &str| {
            let lines = if rng.pct(70) { 1 } else { rng.range(2, 4) };
            for i in 0..lines {
                let n = rng.range(1, 8);
                let words: Vec<&str> = (0..n).map(|_| *rng.pick(WORDS)).collect();
                if i == 1 && rng.pct(30) {
                    out.push_str(&format!("{}{}\n", indent, marker));
                }
                let lead = if rng.pct(15) { "- " } else { "" };
                out.push_str(&format!("{}{} {}{}\n", indent, marker, lead, words.join(" ")));
            }
        };
        let mut out = String::new();
        if self.rng.pct(60) {
            doc(&mut self.rng, &mut out, "", "//!");
            out.push('\n');
        }
        for line in src.lines() {
            let t = line.trim_start();
            let indent = &line[..line.len() - t.len()];
            let item = t.starts_with("fn ") || t.starts_with("async fn ") || t.starts_with("struct ") || t.starts_with("enum ") || t.starts_with("interface ");
            // A field (`f0: i64`, `n: i64`) or a variant (`V1(p0: u8)`) of a type.
            let field = (t.starts_with('f') || t.starts_with("n:")) && !t.starts_with("fn ") && t.contains(": ") && !t.contains('(');
            let member = indent == "    " && (field || t.starts_with('V'));
            if (item && (indent.is_empty() || indent == "    ") && self.rng.pct(50)) || (member && self.rng.pct(25)) {
                doc(&mut self.rng, &mut out, indent, "///");
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    /// `test` blocks after `main`: each calls the functions as `main` does, and asserts on the
    /// trace. Some are `@serial` or `@skip_waits`, some have a `@timeout`.
    fn gen_tests(&mut self) {
        let n = self.rng.range(1, 3);
        for k in 0..n {
            let index = self.fns.len();
            self.f = Fctx { scopes: vec![vec![]], mult: 1, trace: true, print: true, index, ..Default::default() };
            self.f.no_return = 1;
            self.out.push('\n');
            if self.rng.pct(40) {
                self.out.push_str("@serial\n");
            }
            if self.rng.pct(40) {
                self.out.push_str("@timeout(60)\n");
            }
            let skip_waits = self.rng.pct(40);
            let attributes_end = self.out.len();
            let _ = writeln!(self.out, "test \"generated test {}\" {{", k);
            self.ind = 1;
            self.line("var t = Trace { h: 1469598103934665603, n: 0 }");
            self.declare("t", Ty::Struct(usize::MAX), VK::Var);
            self.push_scope();
            for i in 0..self.fns.len() {
                let sig = self.fns[i].clone();
                if sig.is_async || self.rng.pct(30) {
                    continue;
                }
                let call = self.call_text(i, 2).unwrap();
                self.flush_pending();
                match &sig.ret {
                    None => self.line(&call),
                    Some(_) => self.line(&format!("_ = {}", call)),
                }
            }
            let n = self.rng.range(0, 3) as u32;
            for _ in 0..n {
                if self.stmt(2) {
                    break;
                }
            }
            self.pop_scope();
            self.line("assert t.n >= 0");
            self.ind = 0;
            self.out.push_str("}\n");
            // Such a test may not start a thread, whichever function does it or the test itself.
            if skip_waits && !self.out.contains("spawn(") {
                self.out.insert_str(attributes_end, "@skip_waits\n");
            }
        }
    }

    fn feature(&self, n: &str) -> bool {
        let mut f = self.feat.clone();
        f.set(n, true);
        format!("{:?}", f) == format!("{:?}", self.feat)
    }
}

fn lit_text(v: i128) -> String {
    if v < 0 {
        format!("({})", v)
    } else {
        v.to_string()
    }
}

fn paren(s: &str) -> String {
    let simple = s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    if simple || (s.starts_with('(') && s.ends_with(')') && balanced_outer(s)) {
        s.to_string()
    } else {
        format!("({})", s)
    }
}

/// Whether the parentheses that open and close `s` match each other.
fn balanced_outer(s: &str) -> bool {
    let mut depth = 0;
    let mut in_str = false;
    let bytes: Vec<char> = s.chars().collect();
    for (i, &c) in bytes.iter().enumerate() {
        if c == '"' {
            in_str = !in_str;
        }
        if in_str {
            continue;
        }
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 && i != bytes.len() - 1 {
                return false;
            }
        }
    }
    depth == 0
}

pub fn generate(seed: u64, opts: &Options) -> String {
    Gen::new(seed, opts).generate(seed)
}
