//! C generation: one C file for the whole program (SPEC.md section 17).

use std::collections::{HashMap, HashSet};

use crate::ast::{BinOp, ParamMode, UnOp};
use crate::check::always_returns;
use crate::ir::{self, Builtin, Coerce, ExprKind as K, Function, LocalKind, Pat, Program, Stmt};
use crate::lexer::FmtSpec;
use crate::source::{Source, Span};
use crate::types::{IntKind, Ty};

pub const RUNTIME: &str = include_str!("runtime.h");
pub const RUNTIME_ASYNC: &str = include_str!("runtime_async.h");
pub const RUNTIME_SYNC: &str = include_str!("runtime_sync.h");
pub const RUNTIME_MAP: &str = include_str!("runtime_map.h");
pub const RUNTIME_STD: &str = include_str!("runtime_std.h");
/// `math.sin` and the like, for a program that uses one (see `MathSin` in `builtin`).
pub const RUNTIME_MATH: &str = include_str!("runtime_math.h");
pub const RUNTIME_DEV: &str = include_str!("runtime_dev.h");

// ---------- layout ----------

pub struct Layouts {
    pub structs: Vec<Vec<Ty>>,
    pub enums: Vec<Vec<Vec<Ty>>>,
}

/// `Box<T>` held as a plain C pointer; `Box<any I>` is a pointer and a method table.
pub fn is_ptr_box(t: &Ty) -> bool {
    t.is_ptr_like()
}

fn struct_layout(fields: &[(u64, u64)]) -> (u64, u64) {
    let mut size = 0;
    let mut align = 1;
    for &(s, a) in fields {
        let a = a.max(1);
        size = (size + a - 1) / a * a + s;
        align = align.max(a);
    }
    if size == 0 {
        return (1, 1);
    }
    ((size + align - 1) / align * align, align)
}

/// The field types of structs and enums, which sizes are worked out from: all of them
/// (`Layouts`), or only those a size needs (the checker's).
pub trait FieldTypes {
    fn struct_fields(&self, id: usize) -> &[Ty];
    fn enum_variants(&self, id: usize) -> &[Vec<Ty>];
}

impl FieldTypes for Layouts {
    fn struct_fields(&self, id: usize) -> &[Ty] {
        &self.structs[id]
    }
    fn enum_variants(&self, id: usize) -> &[Vec<Ty>] {
        &self.enums[id]
    }
}

pub fn size_align<L: FieldTypes>(t: &Ty, l: &L) -> (u64, u64) {
    size_align_in(t, l, &mut vec![])
}

/// `open` holds the structs and enums whose layout is being worked out. A type that contains
/// itself has no size; the checker reports it, and the bodies it goes on to check see a size
/// of 8 rather than recursing for ever.
fn size_align_in<L: FieldTypes>(t: &Ty, l: &L, open: &mut Vec<Ty>) -> (u64, u64) {
    if matches!(t, Ty::Struct(_) | Ty::Enum(_)) {
        if open.contains(t) {
            return (8, 8);
        }
        open.push(t.clone());
        let r = size_align_open(t, l, open);
        open.pop();
        return r;
    }
    size_align_open(t, l, open)
}

fn size_align_open<L: FieldTypes>(t: &Ty, l: &L, open: &mut Vec<Ty>) -> (u64, u64) {
    match t {
        Ty::Int(k) => ((k.bits() / 8) as u64, (k.bits() / 8) as u64),
        Ty::F32 | Ty::Char => (4, 4),
        Ty::Boxed(b) if matches!(**b, Ty::Any(_)) => (16, 8),
        Ty::F64 | Ty::Boxed(_) | Ty::Param(_) => (8, 8),
        Ty::Any(_) => (16, 8),
        Ty::Fn(..) => (24, 8),
        Ty::CFn(..) => (8, 8),
        Ty::Shared(..) | Ty::Weak(..) | Ty::Task(_) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) => (8, 8),
        Ty::Map(..) => (64, 8),
        Ty::Set(_) => (56, 8),
        Ty::Ptr(_) => (8, 8),
        Ty::Arena | Ty::CString => (24, 8),
        // C knows the size; this is only a guess for choosing how to pass one.
        Ty::CNamed(_) => (32, 8),
        Ty::Iter(_) => (0, 1),
        Ty::Bool => (1, 1),
        Ty::Void | Ty::Never | Ty::Poison => (0, 1),
        Ty::Str | Ty::Slice(_) | Ty::Range(_) => (16, 8),
        Ty::String | Ty::Error | Ty::List(_) => (24, 8),
        Ty::Option(inner) => {
            if is_ptr_box(&inner) {
                (8, 8)
            } else {
                struct_layout(&[(1, 1), size_align_in(inner, l, open)])
            }
        }
        Ty::Result(a, b) => {
            let (sa, aa) = size_align_in(a, l, open);
            let (sb, ab) = size_align_in(b, l, open);
            struct_layout(&[(1, 1), (sa.max(sb), aa.max(ab))])
        }
        Ty::Tuple(ts) => struct_layout(&ts.iter().map(|t| size_align_in(t, l, open)).collect::<Vec<_>>()),
        Ty::Array(e, n) => {
            let (s, a) = size_align_in(e, l, open);
            (s * n, a)
        }
        Ty::Struct(id) => struct_layout(&l.struct_fields(*id).iter().map(|t| size_align_in(t, l, open)).collect::<Vec<_>>()),
        Ty::Enum(id) => {
            let vs = l.enum_variants(*id);
            if vs.iter().all(|v| v.is_empty()) {
                return (4, 4);
            }
            let mut us = 0;
            let mut ua = 1;
            for v in vs {
                let (s, a) = struct_layout(&v.iter().map(|t| size_align_in(t, l, open)).collect::<Vec<_>>());
                us = us.max(s);
                ua = ua.max(a);
            }
            struct_layout(&[(4, 4), (us, ua)])
        }
    }
}

/// Where a debugger finds a standard library module: a copy in `~/.uni/debug/std-VERSION/`,
/// written the first time a `-g` build needs it.
fn std_copy(name: &str, text: &str) -> Option<String> {
    let dir = crate::pkg::home().join("debug").join(format!("std-{}", env!("CARGO_PKG_VERSION")));
    let path = dir.join(name);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
        // Written whole and then renamed, as builds may run at the same time.
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!(".{}.{}", name, std::process::id()));
        std::fs::write(&tmp, text).ok()?;
        std::fs::rename(&tmp, &path).ok()?;
    }
    Some(path.display().to_string())
}

/// Read-only parameters are passed by value when small, otherwise by pointer.
pub fn pass_by_value<L: FieldTypes>(t: &Ty, l: &L) -> bool {
    size_align(t, l).0 <= 16
}

// ---------- names ----------

const C_RESERVED: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum", "extern", "float", "for", "goto", "if",
    "inline", "int", "long", "register", "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union",
    "unsigned", "void", "volatile", "while", "bool", "true", "false", "asm", "typeof", "alignof", "ptr", "len", "cap", "tag", "u", "has", "value",
    "is_err", "ok", "err", "a",
];

/// Names C compilers or the C headers the runtime includes define as plain macros. A field
/// with one of these names expanded into a number or an expression (`unix` is `1` in GNU C,
/// `errno` is `(*__errno_location ())`), so the C did not compile.
const C_MACROS: &[&str] = &[
    "unix", "linux", "i386", "errno", "stdin", "stdout", "stderr", "complex", "imaginary", "noreturn", "alignas", "static_assert",
    "thread_local", "offsetof", "environ",
];

fn field_name(n: &str) -> String {
    if C_RESERVED.contains(&n) || C_MACROS.contains(&n) || n.starts_with("uni_") || n.starts_with('_') {
        format!("{}_", n)
    } else {
        n.to_string()
    }
}

fn c_string(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for &b in s {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'?' => out.push_str("\\?"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{:03o}", b)),
        }
    }
    out.push('"');
    out
}

fn int_lit(v: i128, k: IntKind) -> String {
    match k {
        IntKind::I64 => {
            if v == i64::MIN as i128 {
                "INT64_MIN".into()
            } else {
                format!("INT64_C({})", v)
            }
        }
        IntKind::U64 => format!("UINT64_C({})", v),
        IntKind::I32 => {
            if v == i32::MIN as i128 {
                "INT32_MIN".into()
            } else {
                format!("INT32_C({})", v)
            }
        }
        IntKind::U32 => format!("UINT32_C({})", v),
        _ => format!("(({}){})", k.c_name(), v),
    }
}

pub struct Options {
    pub release: bool,
    pub test: bool,
    /// `-g`: say which Uni line each statement came from, so a debugger steps through the
    /// Uni source and takes breakpoints in it.
    pub lines: bool,
    /// `uni dev`: a build whose code can be replaced while it runs. Calls between the
    /// program's functions go through a table, and the same C serves as the host program
    /// (`-DUNI_DEV_HOST`) and as a library loaded into it later (`-DUNI_DEV_LIB`).
    pub dev: bool,
    /// `uni build --app --target android`: the program is a library that Android's
    /// NativeActivity loads, which `src/android_app.c`, written after `main`, starts.
    pub android_app: bool,
    /// Puts each check's line and column between `PLACE_START` and `PLACE_END`, for code that
    /// compares two versions of a function (`units::reach`); `Parts::without_marks` takes the
    /// marks out before the C is compiled.
    pub mark_places: bool,
}

/// Neither is in the C otherwise: strings are written with escapes.
pub const PLACE_START: char = '\u{2}';
pub const PLACE_END: char = '\u{3}';

/// What `uni dev` compares between two versions of a program to decide how the new one can
/// take over from the old.
#[derive(Default, Clone, Debug)]
pub struct DevInfo {
    /// Every struct and enum, by its Uni name, with a description of its whole layout.
    pub layouts: Vec<(String, String)>,
    /// A hash of `main` as generated: a changed `main` only takes effect by starting it again.
    pub main_hash: u64,
    /// The program hands its state over with `dev.keep` and `dev.checkpoint(mut state)`.
    pub keeps_state: bool,
    pub is_async: bool,
    /// Every function, by its C name: a hash of its code as generated, and of its
    /// signature. A reload compiles only the functions whose code changed.
    pub fns: Vec<(String, u64, u64)>,
    /// The helpers this version defines and puts in cells, by name and a hash of their
    /// declaration: later libraries call them there (`Gen::helper`).
    pub helpers: Vec<String>,
    /// For a library of changed functions: every function it calls through the table.
    pub calls: Vec<String>,
}

/// What a reloadable build of the whole program decided that the code of every later version
/// must agree with: a library with a few changed functions (`generate_dev_patch`) is
/// generated with these instead of looking at the whole program again.
#[derive(Clone, Default)]
pub struct Seed {
    weak_types: HashSet<Ty>,
    atomic_types: HashSet<Ty>,
    shared_parts: HashSet<Ty>,
    shared_changes: Vec<(Ty, Vec<(Vec<u32>, bool)>)>,
    shared_holds: Vec<(Ty, Vec<(Vec<u32>, bool)>)>,
    c_names: std::collections::BTreeSet<String>,
    /// The runtime and the C headers, as the whole program has them: the same text, so the
    /// same precompiled header.
    pub runtime: String,
    pub prelude: String,
}

/// The first line of a function written in one of the program's own files, as panics count
/// lines, or `None` for the standard library's and those the compiler wrote.
fn first_line(src: &Source, f: &Function) -> Option<usize> {
    if f.span == Span::default() {
        return None;
    }
    let fi = src.file_index(f.span.lo);
    if src.files[fi].path.starts_with('<') {
        return None;
    }
    Some(fi * 1000000 + src.line_col(f.span.lo).0)
}

/// The type of a pointer to a helper declared by `proto` (`static void name(T *x)`):
/// `void (*)(T *x)`. `None` if the declaration is not of that plain form.
fn helper_cast(proto: &str, name: &str) -> Option<String> {
    let at = proto.find(&format!(" {}(", name)).or_else(|| proto.find(&format!("*{}(", name)).map(|i| i + 1).map(|i| i - 1))?;
    let mut ret = proto[..at + 1].trim();
    for kw in ["static ", "inline "] {
        ret = ret.strip_prefix(kw).unwrap_or(ret).trim();
    }
    let ret = ret.strip_prefix("inline ").unwrap_or(ret).trim();
    if ret.is_empty() || !ret.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ' ' || c == '*') {
        return None;
    }
    let params_at = proto.find(&format!("{}(", name))? + name.len();
    let params = &proto[params_at..];
    if !params.ends_with(')') {
        return None;
    }
    Some(format!("{} (*){}", ret, params))
}

/// A hash of where every function of the program's own files starts: a library that changes
/// no code still has to be loaded when one moved, for its panics to give the right lines.
pub fn dev_lines_hash(p: &Program, src: &Source) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for f in &p.fns {
        if !f.tparams.is_empty() || f.is_extern {
            continue;
        }
        if let Some(l) = first_line(src, f) {
            h = (h ^ fnv(&f.c_name)).wrapping_mul(0x100000001b3);
            h = (h ^ l as u64).wrapping_mul(0x100000001b3);
        }
    }
    h
}

impl Seed {
    /// Whether code generated with either lays out values the same way: then a library made
    /// with one can be loaded into a program built with the other.
    pub fn same_layouts(&self, o: &Seed) -> bool {
        self.weak_types == o.weak_types && self.atomic_types == o.atomic_types && self.shared_changes == o.shared_changes && self.shared_holds == o.shared_holds
    }
}

pub fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// The locals a pattern binds, each with the path from the matched value to its part: the
/// same paths the move checker uses, so both agree on which parts are separate.
fn pat_paths(p: &Pat, path: &mut Vec<u32>, out: &mut Vec<(usize, Vec<u32>)>) {
    let mut inside = |seg: u32, a: &Pat, path: &mut Vec<u32>| {
        path.push(seg);
        pat_paths(a, path, out);
        path.pop();
    };
    match p {
        Pat::Bind(id) => out.push((*id, path.clone())),
        Pat::Variant { index, args, .. } => {
            for (k, a) in args.iter().enumerate() {
                inside(0x2_0000 | ((*index as u32) << 8) | k as u32, a, path);
            }
        }
        Pat::Tuple(args) => {
            for (k, a) in args.iter().enumerate() {
                inside(0x1_0000 | k as u32, a, path);
            }
        }
        Pat::Some(a) => inside(0xF_0001, a, path),
        Pat::Ok(a) => inside(0xF_0004, a, path),
        Pat::Err(a) => inside(0xF_0005, a, path),
        Pat::Deref(a) => inside(0xF_0002, a, path),
        _ => {}
    }
}

/// A view into a `shared mut` object, for the check that it is not changed meanwhile.
#[derive(Clone)]
struct Origin {
    /// The place the handle to the object is in, when that is inside another `shared mut`
    /// object, which could drop the handle: the view depends on that place too.
    outer: Option<Box<Origin>>,
    /// C for the object's address.
    object: String,
    /// What the object holds.
    ty: Ty,
    /// The path of fields from the object's value to what is viewed.
    path: Vec<u32>,
    /// Inside an element of the list or map at `path`.
    deep: bool,
    /// The variable holding the counters as they were, and the function that reads them.
    guard: Option<(String, String)>,
    /// Where the view can be used (`Gen::view_regions`).
    region: usize,
    /// A `var` view, which may point somewhere else later: `object` is null when it is not
    /// inside a shared object, the function is held in a variable, and `ty` and `path` say
    /// nothing.
    dynamic: bool,
    /// For a `var` view, the variable holding the function that counts a call as holding
    /// where it points now (`call_guards`).
    held: Option<String>,
}

/// A piece of C for the `shared mut` checks that a release build leaves out when it cannot
/// matter (SPEC.md section 16). Each is written between markers and decided once the whole
/// program is generated, from what may run while it is in force.
enum Site {
    /// A view's or a loop's check, with the function that adds up its counters: needed if
    /// something run in the region may change a place it depends on.
    Check { region: usize, func: String },
    /// A call counting a place as held while it runs: needed if something run in the region
    /// may change what is held, or, for a place the call is given as `mut` (`lent`), if a
    /// view anywhere may be made through a handle of what is held.
    Hold { region: usize, ty: Ty, j: usize, lent: bool },
    /// Counting a change: needed if a check that is kept reads the counter.
    Bump { ty: Ty, k: usize },
    /// Checking that no call holds a place about to change, with the function that adds up
    /// the holds: needed if a hold it reads is kept.
    HoldCheck { func: String },
    /// Checking that no call in progress was given as `mut` a place a view is made of
    /// through a handle, with the function that adds up those holds: needed if a hold it
    /// reads is kept.
    LentCheck { func: String },
}

/// The pieces of the `shared mut` checks as decided: whether each is kept, the new number of
/// a counter it names, and the counters kept for each type, by their old numbers.
struct Sites {
    keep: Vec<bool>,
    index: Vec<Option<usize>>,
    ver: HashMap<(Ty, usize), usize>,
    hold: HashMap<(Ty, usize), usize>,
}

impl Sites {
    /// C without the markers: each piece as kept, or `(void)0`.
    fn apply(&self, text: &str) -> String {
        if !text.contains('\u{1}') {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('\u{1}') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let mid = after.find('\u{2}').expect("site marker");
            let end = after.find('\u{3}').expect("site marker");
            let site: usize = after[..mid].parse().expect("site number");
            if self.keep[site] {
                let code = &after[mid + 1..end];
                match self.index[site] {
                    Some(n) => out.push_str(&code.replace('\u{4}', &n.to_string())),
                    None => out.push_str(code),
                }
            } else {
                out.push_str("(void)0");
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }
}

/// What may run in a part of the program: a function, a loop, an iterator chain, or a call
/// given a place inside a `shared mut` object.
#[derive(Default)]
struct Region {
    /// The places changed, by type and index in `shared_changes`.
    changes: Vec<(Ty, usize)>,
    /// The functions called, whose own regions add to this one.
    calls: Vec<usize>,
    /// Code the compiler cannot see may run: a function value, an interface method, C, or
    /// other tasks during an `await`.
    any: bool,
}

struct Scope {
    drops: Vec<(String, Ty)>,
    loop_body: bool,
    temp_depth: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Exit {
    Return,
    Loop,
}

struct Gen<'a> {
    p: &'a Program,
    src: &'a Source,
    opts: &'a Options,
    owned_s: Vec<bool>,
    owned_e: Vec<bool>,
    fwd: String,
    defs: String,
    protos: String,
    helpers_out: String,
    funcs: String,
    defined: HashSet<String>,
    user_done: HashSet<Ty>,
    helpers: HashSet<String>,
    f: Option<&'a Function>,
    out: String,
    ind: usize,
    tmp: usize,
    temps: Vec<Vec<(String, Ty, bool)>>,
    /// For each loop being generated, the label `continue` jumps to when it is not C's own.
    continues: Vec<Option<String>>,
    /// The label the next loop body gets, set by the loop that opens it.
    next_continue: Option<String>,
    scopes: Vec<Scope>,
    /// Types used with `weak`: their allocations carry a second counter.
    weak_types: HashSet<Ty>,
    /// Reference-counted boxes whose layout is written once every other type is defined.
    pending_rc: Vec<Ty>,
    /// Tuples, optionals, results and arrays reached only through a pointer (as the elements
    /// of a list), declared at once and defined later: a type that holds a list of them may be
    /// one they hold, as `enum Node { Pairs(entries: List<(Node, Node)>) }`.
    pending_ptr: Vec<(String, Ty)>,
    /// The names of those declared and not yet defined.
    declared_only: HashSet<String>,
    /// The places inside each `shared mut` type that the program changes, as
    /// (path of fields, inside an element). Each has a counter in the object if a check that
    /// is kept reads it.
    shared_changes: Vec<(Ty, Vec<(Vec<u32>, bool)>)>,
    /// The functions that read those counters for one view: (name, type, path,
    /// inside an element, a loop's sequence). Written once every change is known.
    shared_checks: Vec<(String, Ty, Vec<u32>, bool, bool)>,
    /// The views in this function that point into a `shared mut` object.
    origins: HashMap<usize, Origin>,
    /// For each mutable view into a `shared mut` object, the mutable views it was made from.
    mut_via: HashMap<usize, Vec<usize>>,
    /// With `-g`: the full path of each source file, for `#line`.
    line_files: Vec<String>,
    /// With `-g`: the `#line` of the statement being generated.
    cur_line: Option<String>,
    /// Reloadable builds: each function's name with the type of a pointer to it, the text of
    /// every function by index, and whether `dev.keep` is used.
    dev_casts: Vec<(String, String)>,
    only: Option<&'a HashSet<String>>,
    /// A library with only the functions in `only`, generated without looking at the rest of
    /// the program, which `Seed` holds what was decided of.
    patch: Option<&'a Seed>,
    /// The functions it defines, by id: functions an earlier version of a changed one made
    /// (its closures) may have the same C names.
    patch_ids: Vec<usize>,
    /// Under `uni dev`: the helpers the running program has in its cells, by name and a hash
    /// of their declaration, which a library of changed functions calls instead of
    /// compiling; those this unit calls so, by index in `uni_h_v`; and those it defines.
    borrow: Option<&'a HashSet<String>>,
    borrowed: Vec<String>,
    own_helpers: Vec<(String, String)>,
    /// The stubs closure values point at in a reloadable build.
    dev_stubs: String,
    fn_texts_all: Vec<(usize, String)>,
    dev_keeps: bool,
    /// The places inside each `shared mut` type that calls are given, as
    /// `shared_changes`. Each has a counter in the object, above zero during such a call.
    shared_holds: Vec<(Ty, Vec<(Vec<u32>, bool)>)>,
    /// The functions that add up those counters for one changed place: (name, type, path, inside an element).
    shared_held_fns: Vec<(String, Ty, Vec<u32>, bool)>,
    /// The functions that count a call as holding a place, for `var` views: (name, type,
    /// index in `shared_holds`).
    shared_hold_fns: Vec<(String, Ty, usize)>,
    /// The functions that add up the holds of calls given a place as `mut`, for a view of one
    /// place: (name, type, path).
    shared_lent_fns: Vec<(String, Ty, Vec<u32>)>,
    /// The types a value inside a `shared mut` object may have, worked out when first needed.
    shared_parts: Option<HashSet<Ty>>,
    /// `mut` arguments whose call checks them itself before it holds them.
    own_holds: HashSet<(u32, u32)>,
    /// Generating a tuple or list whose parts are already held (`in_order`).
    in_parts: bool,
    /// The same for the arguments of a builtin.
    in_builtin: bool,
    /// The statement being generated may change a `shared mut` object between its start and
    /// a use of a view in it (a call, a builtin, an interpolation): each use of a view kept
    /// in a variable checks it again (`local_checks`).
    use_checks: bool,
    /// Code that may change such an object has run in the statement so far, as generated.
    ran: bool,
    /// The variable each `shared mut` handle worked out by a call or an index was last kept
    /// in, by the span of the handle's expression.
    handle_vars: HashMap<(u32, u32), String>,
    /// Parts of an operator or a tuple reached through a handle worked out by a call or an
    /// index, by address, with the region of what runs after them (`in_order`): each is held
    /// once it is worked out, until `late_after` runs.
    late_parts: Vec<(usize, usize)>,
    late_after: String,
    /// The `String`, by address, whose byte the place being generated writes (`s[i] = b`, `mut
    /// s[i]`): its text is made its own first, as text shared with a literal is read-only.
    string_write: usize,
    /// Inside a release build's `for i in a..b` loop: a variable indexed by `i` whose length
    /// the loop cannot change, the loop's variable, and the C variable that says, worked out
    /// once before the loop, whether every `i` of the loop is in bounds (`in_range_bases`).
    in_range: Vec<(usize, usize, String)>,
    /// How many places holding a handle a view in this function can depend on, the view's own
    /// included: the length of each `var` view's chain of guards (`guard_local`).
    handle_depth: Option<usize>,
    /// The checks that may be left out, by the number in their markers.
    sites: Vec<Site>,
    /// The functions of checks that are always kept: a `var` view's.
    kept_checks: HashSet<String>,
    regions: Vec<Region>,
    /// The regions being generated, innermost last. What is generated is noted in each.
    open_regions: Vec<usize>,
    /// Where a view made now can be used: the function's region or the innermost loop's.
    view_regions: Vec<usize>,
    /// The region of each function generated.
    fn_regions: HashMap<usize, usize>,
    /// Types whose `shared` handles cross threads: their counts change atomically.
    atomic_types: HashSet<Ty>,
    /// Generating an async function: locals and temporaries live in its frame, `F->name`.
    async_mode: bool,
    frame_fields: Vec<(String, String)>,
    resume_points: usize,
    /// A map or set type was generated, so the map runtime is included.
    uses_map: bool,
    /// A function of `io`, `fs`, `os` or `process` is called.
    uses_std: bool,
    uses_math: bool,
    uses_sync: bool,
    /// The names the program reaches through `import c` (`c.NAME` as a value or a call),
    /// which a header's macro may stand for: kept when the headers' other macros are undone.
    c_names: std::collections::BTreeSet<String>,
    /// C may call a Uni function (an `@export fn`, or one given to C as an `extern fn` value),
    /// perhaps on a thread of its own, which may send on a channel a task waits on: the event
    /// loop then never decides that nothing can wake its tasks.
    c_callbacks: bool,
    /// The functions the program can reach, and those still to be generated. Nothing else is
    /// written to the C file, so a program pays only for the parts of a module it uses.
    needed: Vec<bool>,
    queue: Vec<usize>,
    fn_texts: Vec<(usize, String)>,
    /// In an async function: the cleanup helpers made so far (what each drops, and its name),
    /// and their C code. Exits share them, so cleanup code does not grow with exits × variables.
    shared_cleanups: Vec<(Vec<String>, String)>,
    shared_cleanup_code: String,
    /// A value the next block owns from its start: an `if const` binding of a new value.
    pending_drop: Option<(String, Ty)>,
    /// While the conversion of a `?` is generated: the error it passes on, as a C lvalue.
    try_err: Option<String>,
}

/// The C of a program in the parts it is made of. `single` joins them into one C file; a
/// debug build puts them in several (`units.rs`), compiled and cached one by one.
pub struct Parts {
    /// The runtime headers the program needs, as one text.
    pub runtime: String,
    /// `#include`s of the C headers the program imports, and the macros `extern fn` uses.
    pub prelude: String,
    /// Forward declarations of types, then their definitions, in an order C accepts.
    pub fwd: String,
    pub defs: String,
    /// One declaration per line: helpers, functions, method tables.
    pub protos: String,
    /// The helpers' definitions: drop, copy, print, hash and the like for each type.
    pub helpers: String,
    /// Each function's definition, by function index, in that order.
    pub fns: Vec<(usize, String)>,
    /// Definitions written after the functions (the debug checks' counters).
    pub tail: String,
    /// The C `main`.
    pub main: String,
}

impl Parts {
    /// The C as it is without `Options::mark_places`.
    pub fn without_marks(mut self) -> Parts {
        let marked = |t: &mut String| t.retain(|c| c != PLACE_START && c != PLACE_END);
        [&mut self.helpers, &mut self.tail, &mut self.main].into_iter().chain(self.fns.iter_mut().map(|f| &mut f.1)).for_each(marked);
        self
    }

    /// The whole program as one C file.
    pub fn single(&self) -> String {
        format!("{}{}", self.runtime, self.program())
    }

    /// The program after its runtime and C headers, for a C compiler that has both
    /// precompiled.
    pub fn body(&self) -> String {
        let mut out = String::with_capacity(self.defs.len() + self.helpers.len() + self.fns.iter().map(|f| f.1.len()).sum::<usize>() + 4096);
        out.push_str(&self.fwd);
        out.push_str(&self.defs);
        out.push_str(&self.protos);
        out.push_str(&self.helpers);
        for (_, text) in &self.fns {
            out.push_str(text);
        }
        out.push_str(&self.tail);
        out.push_str(&self.main);
        out
    }

    /// The whole program as one C file without the runtime, for a C compiler that has the
    /// runtime precompiled.
    pub fn program(&self) -> String {
        let mut out = String::with_capacity(self.defs.len() + self.helpers.len() + self.fns.iter().map(|f| f.1.len()).sum::<usize>() + 4096);
        out.push_str(&self.prelude);
        out.push_str("\n/* ---------- types ---------- */\n");
        out.push_str(&self.fwd);
        out.push_str(&self.defs);
        out.push_str("\n/* ---------- declarations ---------- */\n");
        out.push_str(&self.protos);
        out.push_str("\n/* ---------- helpers ---------- */\n");
        out.push_str(&self.helpers);
        out.push_str("/* ---------- program ---------- */\n");
        for (_, text) in &self.fns {
            out.push_str(text);
        }
        out.push_str(&self.tail);
        out.push_str(&self.main);
        out
    }
}

/// What the `__objc` helpers call: the Objective-C runtime, under names of their own so that
/// headers a program imports do not clash.
const OBJC_DECLS: &str = "#if defined(__APPLE__)
#define UNI_OBJC_SYM2(x) #x
#define UNI_OBJC_SYM1(x) UNI_OBJC_SYM2(x)
#define UNI_OBJC_SYM(name) UNI_OBJC_SYM1(__USER_LABEL_PREFIX__) name
extern void uni_objc_msgSend(void) __asm__(UNI_OBJC_SYM(\"objc_msgSend\"));
#if defined(__x86_64__)
extern void uni_objc_msgSend_stret(void) __asm__(UNI_OBJC_SYM(\"objc_msgSend_stret\"));
#endif
extern void uni_objc_msgSendSuper(void) __asm__(UNI_OBJC_SYM(\"objc_msgSendSuper\"));
extern void *uni_objc_sel_registerName(const char *) __asm__(UNI_OBJC_SYM(\"sel_registerName\"));
extern void *uni_objc_getClass(const char *) __asm__(UNI_OBJC_SYM(\"objc_getClass\"));
extern void *uni_objc_class_getSuperclass(void *) __asm__(UNI_OBJC_SYM(\"class_getSuperclass\"));
extern void *uni_objc_class_getInstanceVariable(void *, const char *) __asm__(UNI_OBJC_SYM(\"class_getInstanceVariable\"));
extern long uni_objc_ivar_getOffset(void *) __asm__(UNI_OBJC_SYM(\"ivar_getOffset\"));
#endif
";

/// Binds an `extern fn`'s own C name to its symbol (`__asm__(UNI_SYM("name"))`).
pub const UNI_SYM_MACROS: &str = "#define UNI_SYM_STR2(x) #x\n#define UNI_SYM_STR(x) UNI_SYM_STR2(x)\n#define UNI_SYM(name) UNI_SYM_STR(__USER_LABEL_PREFIX__) name\n";

pub fn generate(p: &Program, src: &Source, opts: &Options) -> String {
    generate_parts(p, src, opts).single()
}

/// The program's C in parts, for a build that compiles it as several C files.
pub fn generate_parts(p: &Program, src: &Source, opts: &Options) -> Parts {
    generate_dev_parts(p, src, opts, None).0
}

/// With `only`, a reloadable build that defines just the functions named (by C name): the
/// others are declared, and calls to them go through the function table to the code that is
/// already loaded.
pub fn generate_dev_parts(p: &Program, src: &Source, opts: &Options, only: Option<&HashSet<String>>) -> (Parts, DevInfo) {
    let (c, info, _) = gen_dev(p, src, opts, only, None);
    (c, info)
}

/// A reloadable build of the whole program, with what a library of changed functions must
/// agree with.
pub fn generate_dev_full(p: &Program, src: &Source, opts: &Options) -> (Parts, DevInfo, Seed) {
    let (c, info, seed) = gen_dev(p, src, opts, None, None);
    (c, info, seed.expect("a whole program"))
}

/// A library with new code for the functions `fns` (by C name) of a program whose whole
/// reloadable build gave `seed`. Its `DevInfo` has only these functions. An error says why
/// the library would not agree with the build: then the whole program is generated again.
pub fn generate_dev_patch(p: &Program, src: &Source, opts: &Options, seed: &Seed, ids: &[usize], helpers: &HashSet<String>) -> Result<(Parts, DevInfo), String> {
    let fns: HashSet<String> = ids.iter().map(|&i| p.fns[i].c_name.clone()).collect();
    let (c, info, after) = gen_dev(p, src, opts, Some(&fns), Some((seed, ids, helpers)));
    let after = after.expect("a seed");
    if after.weak_types.len() != seed.weak_types.len() || after.atomic_types.len() != seed.atomic_types.len() {
        return Err("the new code uses `weak` or `shared` values as no code did before".into());
    }
    if after.shared_changes != seed.shared_changes || after.shared_holds != seed.shared_holds {
        return Err("the new code changes `shared mut` objects in a way no code did before".into());
    }
    if after.shared_parts.len() != seed.shared_parts.len() {
        return Err("the new code holds `shared mut` objects where no code did before".into());
    }
    if !after.c_names.is_subset(&seed.c_names) {
        return Err("the new code uses a C name no code did before".into());
    }
    Ok((c, info))
}

fn gen_dev(p: &Program, src: &Source, opts: &Options, only: Option<&HashSet<String>>, patch: Option<(&Seed, &[usize], &HashSet<String>)>) -> (Parts, DevInfo, Option<Seed>) {
    let (patch, patch_ids, borrow) = match patch {
        Some((s, ids, b)) => (Some(s), ids.to_vec(), Some(b)),
        None => (None, vec![], None),
    };
    let mut g = Gen {
        only,
        patch,
        patch_ids,
        borrow,
        borrowed: vec![],
        own_helpers: vec![],
        p,
        src,
        opts,
        owned_s: p.structs.iter().map(|s| s.has_drop()).collect(),
        owned_e: p.enums.iter().map(|e| e.has_drop()).collect(),
        fwd: String::new(),
        defs: String::new(),
        protos: String::new(),
        helpers_out: String::new(),
        funcs: String::new(),
        defined: HashSet::new(),
        user_done: HashSet::new(),
        helpers: HashSet::new(),
        f: None,
        out: String::new(),
        ind: 0,
        tmp: 0,
        temps: vec![],
        continues: vec![],
        next_continue: None,
        scopes: vec![],
        weak_types: HashSet::new(),
        pending_rc: vec![],
        pending_ptr: vec![],
        declared_only: HashSet::new(),
        shared_changes: vec![],
        shared_checks: vec![],
        origins: HashMap::new(),
        mut_via: HashMap::new(),
        line_files: vec![],
        cur_line: None,
        dev_casts: vec![],
        dev_stubs: String::new(),
        fn_texts_all: vec![],
        dev_keeps: false,
        shared_holds: vec![],
        shared_held_fns: vec![],
        shared_hold_fns: vec![],
        shared_parts: None,
        shared_lent_fns: vec![],
        own_holds: HashSet::new(),
        in_parts: false,
        in_builtin: false,
        use_checks: false,
        ran: false,
        handle_vars: HashMap::new(),
        late_parts: vec![],
        late_after: String::new(),
        string_write: 0,
        in_range: vec![],
        handle_depth: None,
        sites: vec![],
        kept_checks: HashSet::new(),
        regions: vec![],
        open_regions: vec![],
        view_regions: vec![],
        fn_regions: HashMap::new(),
        atomic_types: HashSet::new(),
        async_mode: false,
        frame_fields: vec![],
        resume_points: 0,
        uses_map: false,
        uses_std: false,
        uses_math: false,
        uses_sync: false,
        c_names: Default::default(),
        c_callbacks: false,
        needed: vec![false; p.fns.len()],
        queue: vec![],
        fn_texts: vec![],
        shared_cleanups: vec![],
        shared_cleanup_code: String::new(),
        pending_drop: None,
        try_err: None,
    };
    match patch {
        Some(seed) => {
            // What the program had, and what the new functions add, which must be nothing.
            let fns: Vec<&Function> = g.patch_ids.iter().map(|&i| &p.fns[i]).collect();
            g.weak_types = seed.weak_types.clone();
            g.weak_types.extend(weak_types_in(&[], &[], &fns));
            g.atomic_types = seed.atomic_types.clone();
            g.atomic_types.extend(atomic_types_in(p, &fns));
            let mut parts = seed.shared_parts.clone();
            let mut objects = vec![];
            for f in &fns {
                for l in &f.locals {
                    shared_mut_objects(&l.ty, &mut objects);
                }
                shared_mut_objects(&f.ret, &mut objects);
            }
            parts.extend(objects);
            g.shared_parts = Some(parts);
            g.shared_changes = seed.shared_changes.clone();
            g.shared_holds = seed.shared_holds.clone();
        }
        None => {
            g.weak_types = weak_types(p);
            g.atomic_types = atomic_types(p);
        }
    }
    g.compute_owned();
    let mut info = DevInfo::default();
    let (c, seed) = g.run(&mut info);
    (c, info, seed)
}

/// Every `T` with a `weak T` anywhere in these types and functions.
fn weak_types_in(structs: &[ir::StructDef], enums: &[ir::EnumDef], fns: &[&Function]) -> HashSet<Ty> {
    fn scan(t: &Ty, out: &mut HashSet<Ty>) {
        match t {
            Ty::Weak(e, _) => {
                out.insert((**e).clone());
                scan(e, out);
            }
            Ty::Shared(e, _) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Range(e) | Ty::Iter(e) | Ty::Set(e) => scan(e, out),
            Ty::Result(a, b) | Ty::Map(a, b) => {
                scan(a, out);
                scan(b, out);
            }
            Ty::Tuple(ts) => ts.iter().for_each(|t| scan(t, out)),
            Ty::Fn(ps, r, _) => {
                ps.iter().for_each(|t| scan(t, out));
                scan(r, out);
            }
            _ => {}
        }
    }
    let mut out = HashSet::new();
    for s in structs {
        s.fields.iter().for_each(|f| scan(&f.ty, &mut out));
    }
    for e in enums {
        e.variants.iter().for_each(|v| v.fields.iter().for_each(|f| scan(&f.ty, &mut out)));
    }
    for f in fns {
        scan(&f.ret, &mut out);
        f.locals.iter().for_each(|l| scan(&l.ty, &mut out));
        ir::walk_block(&f.body, &mut |e| scan(&e.ty, &mut out));
    }
    out
}

fn weak_types(p: &Program) -> HashSet<Ty> {
    let fns: Vec<&Function> = p.fns.iter().collect();
    weak_types_in(&p.structs, &p.enums, &fns)
}

/// Every `T` whose `shared T` handles reach a worker thread through `spawn`.
fn atomic_types(p: &Program) -> HashSet<Ty> {
    let fns: Vec<&Function> = p.fns.iter().collect();
    atomic_types_in(p, &fns)
}

fn atomic_types_in(p: &Program, fns: &[&Function]) -> HashSet<Ty> {
    fn scan(p: &Program, t: &Ty, out: &mut HashSet<Ty>, seen: &mut HashSet<usize>) {
        match t {
            Ty::Shared(e, _) => {
                out.insert((**e).clone());
                scan(p, e, out, seen);
            }
            // A mutex or channel is made to be used from several threads.
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) => scan(p, e, out, seen),
            Ty::Result(a, b) | Ty::Map(a, b) => {
                scan(p, a, out, seen);
                scan(p, b, out, seen);
            }
            Ty::Tuple(ts) => ts.iter().for_each(|t| scan(p, t, out, seen)),
            Ty::Struct(id) => {
                if seen.insert(*id) {
                    for f in &p.structs[*id].fields {
                        scan(p, &f.ty, out, seen);
                    }
                }
            }
            Ty::Enum(id) => {
                if seen.insert(usize::MAX - *id) {
                    for v in &p.enums[*id].variants {
                        for f in &v.fields {
                            scan(p, &f.ty, out, seen);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = HashSet::new();
    for f in fns {
        ir::walk_block(&f.body, &mut |e| {
            if let K::Builtin(Builtin::Spawn, args) = &e.kind {
                scan(p, &e.ty, &mut out, &mut HashSet::new());
                if let K::Closure(c) = &args[0].expr.kind {
                    for x in &c.captures {
                        scan(p, &x.ty, &mut out, &mut HashSet::new());
                    }
                }
            }
        });
    }
    out
}

fn expr_locks(e: &ir::Expr) -> bool {
    let mut found = false;
    ir::walk_expr(e, &mut |x| found |= matches!(x.kind, K::Builtin(b, _) if b.is_lock()));
    found
}

fn stmt_locks(s: &Stmt) -> bool {
    let mut found = false;
    ir::walk_stmt(s, &mut |x| found |= matches!(x.kind, K::Builtin(b, _) if b.is_lock()));
    found
}

pub(crate) fn produces_new(p: &Program, e: &ir::Expr) -> bool {
    match &e.kind {
        K::Coerce(Coerce::SharedDeref, _) | K::Builtin(Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite, _) => false,
        K::Call(f, _, _, _) if p.fns[*f].ret_ref => false,
        K::Local(_)
        | K::Deref(_)
        | K::TryErr
        | K::Field(..)
        | K::TupleField(..)
        | K::ErrorMessage(_)
        | K::Index(..)
        | K::SliceRange(..)
        | K::Coerce(Coerce::BoxDeref | Coerce::StrView | Coerce::ListSlice | Coerce::ArraySlice | Coerce::Views, _)
        | K::Coalesce(_, _, true)
        | K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, _) => false,
        K::Iter(l) if l.gives_view() => false,
        K::Unwrap(b) => produces_new(p, b),
        // A read-only argument evaluated ahead of the call is a copy of a value that is
        // dropped where it was made.
        K::Hoisted(_, _, owned) => *owned,
        _ => true,
    }
}

/// An expression whose evaluation has no side effects, so its order relative to others does not matter.
/// Whether evaluating `e` may leave the statement early, through a `?`, a `return` or `break`
/// in a block or `match` used as a value, or an `await` that the task's cancellation ends.
/// Owned operands made before such an expression are held in statement temporaries.
fn may_leave(e: &ir::Expr) -> bool {
    // A block or `match` is enough, so what is inside them is not looked at.
    matches!(e.kind, K::Try(..) | K::Block(..) | K::Match(..) | K::Await(..)) || ir::children(e).into_iter().any(may_leave)
}

/// Whether an operand moves a variable that another one reads: a move empties the variable,
/// so the operands must then run in order.
fn moves_read(items: &[(&ir::Expr, Pass)]) -> bool {
    if items.len() < 2 || !items.iter().any(|(e, _)| matches!(e.kind, K::Move(_))) {
        return false;
    }
    let (mut moved, mut used): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    // A block or `match` may use anything in its statements and arms.
    let mut opaque = false;
    fn walk(e: &ir::Expr, moved: &mut Vec<usize>, used: &mut Vec<usize>, opaque: &mut bool) {
        match &e.kind {
            K::Move(b) if matches!(b.kind, K::Local(_)) => {
                if let K::Local(id) = b.kind {
                    moved.push(id);
                }
            }
            K::Local(id) => used.push(*id),
            K::Block(..) | K::Match(_) | K::Closure(_) | K::Iter(_) => *opaque = true,
            _ => {
                for c in ir::children(e) {
                    walk(c, moved, used, opaque);
                }
            }
        }
    }
    for (e, _) in items {
        walk(e, &mut moved, &mut used, &mut opaque);
    }
    !moved.is_empty() && (opaque || moved.iter().any(|id| used.contains(id) || moved.iter().filter(|m| *m == id).count() > 1))
}

/// The `String` whose byte `place` is, by address, when it is one (`s[i]`); 0 otherwise.
fn string_byte(place: &ir::Expr) -> usize {
    match &place.kind {
        K::Index(b, _) if b.ty == Ty::String => &**b as *const ir::Expr as usize,
        _ => 0,
    }
}

/// A value that reads nothing: a literal, or one worked out from literals.
fn is_constant(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Char(_) | K::StrLit(_) | K::StringLit(_) | K::MathConst(_) | K::NoneLit => true,
        K::Unary(_, b) | K::Coerce(_, b) | K::Cast(b) => is_constant(b),
        _ => false,
    }
}

/// Whether operands must be worked out into temporaries for them to run left to right, as
/// C leaves the order of a call's arguments and of an operator's operands unspecified: one
/// does more than read (a call, an assignment, a move, something that may trap), and another
/// reads something it could change, as in `pair(i, next(mut i))`.
fn needs_order<'e>(items: impl IntoIterator<Item = &'e ir::Expr>) -> bool {
    let (mut effects, mut reads) = (0, 0);
    for e in items {
        // Making a closure runs nothing: what it does runs when it is called.
        if matches!(e.kind, K::Closure(_)) {
            continue;
        }
        effects += usize::from(!is_simple(e));
        reads += usize::from(!is_constant(e));
    }
    effects >= 1 && reads >= 2
}

/// Whether a place is reached through a `shared mut` handle worked out by a call or an index,
/// which is known only once the place is generated (`Gen::handle_vars`).
fn computed_handle(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Coerce(Coerce::SharedDeref, h) => !is_simple(h) || computed_handle(h),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) | K::Coerce(_, b) => computed_handle(b),
        K::Iter(l) if l.gives_view() => computed_handle(&l.seq),
        K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, args) => computed_handle(&args[0].expr),
        K::Builtin(b, args) if b.is_text_part() => computed_handle(&args[0].expr),
        _ => false,
    }
}

/// A variable, or a field of one: reading it twice reads nothing more than once.
fn plain_path(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Local(_) => true,
        K::Field(b, _) | K::TupleField(b, _) => plain_path(b),
        _ => false,
    }
}

fn is_simple(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Char(_) | K::StrLit(_) | K::StringLit(_) | K::Local(_) | K::TryErr | K::MathConst(_) | K::NoneLit => true,
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Len(b) | K::Unary(_, b) | K::Move(b) => is_simple(b),
        K::Coerce(_, b) => is_simple(b),
        K::Cast(b) => is_simple(b),
        K::Binary(op, a, b) => !matches!(op, BinOp::Div | BinOp::Rem) && is_simple(a) && is_simple(b),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Value,
    Borrow,
    /// By address, to be read.
    Addr,
    /// By address, to be changed: a `mut` argument.
    Change,
}

fn wrap(prelude: String, e: String) -> String {
    if prelude.is_empty() {
        return e;
    }
    // A place such as a map slot, `(*p)`, stays a place: the pointer comes out of the block.
    if let Some(inner) = deref_inner(&e) {
        return format!("(*({{ {}{}; }}))", prelude, inner);
    }
    format!("({{ {}{}; }})", prelude, e)
}

/// `X` when `e` is `(*X)` as a whole.
fn deref_inner(e: &str) -> Option<&str> {
    let inner = e.strip_prefix("(*")?.strip_suffix(')')?;
    let mut depth = 0i32;
    for c in inner.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            _ => {}
        }
    }
    if depth == 0 {
        Some(inner)
    } else {
        None
    }
}

/// The key (or element) and value types of a map or set.
fn map_parts(t: &Ty) -> (Ty, Option<Ty>) {
    match t {
        Ty::Map(k, v) => ((**k).clone(), Some((**v).clone())),
        Ty::Set(e) => ((**e).clone(), None),
        _ => unreachable!("not a map or set"),
    }
}

struct SourceLoop {
    setup: Vec<String>,
    head: String,
    fetch: String,
    elem: String,
    elem_ty: Ty,
    /// A map's value, beside its key.
    second: Option<String>,
}

fn is_lvalue(p: &Program, e: &ir::Expr) -> bool {
    match &e.kind {
        K::Local(_) | K::Deref(_) | K::Index(..) | K::Coerce(Coerce::BoxDeref | Coerce::SharedDeref, _) | K::TryErr => true,
        K::Builtin(Builtin::MapSlot | Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite, _) => true,
        K::Call(f, _, _, _) => p.fns[*f].ret_ref,
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) => is_lvalue(p, b),
        K::Unwrap(b) => is_lvalue(p, b),
        _ => false,
    }
}

impl<'a> Gen<'a> {
    // ---------- ownership ----------

    fn compute_owned(&mut self) {
        loop {
            let mut changed = false;
            for i in 0..self.p.structs.len() {
                if !self.owned_s[i] && self.p.structs[i].fields.iter().any(|f| self.owned(&f.ty)) {
                    self.owned_s[i] = true;
                    changed = true;
                }
            }
            for i in 0..self.p.enums.len() {
                if !self.owned_e[i] && self.p.enums[i].variants.iter().any(|v| v.fields.iter().any(|f| self.owned(&f.ty))) {
                    self.owned_e[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn owned(&self, t: &Ty) -> bool {
        match t {
            Ty::String | Ty::List(_) | Ty::Boxed(_) | Ty::Error | Ty::Fn(..) | Ty::Shared(..) | Ty::Weak(..) | Ty::Task(_) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) | Ty::Map(..) | Ty::Set(_) | Ty::CString => true,
            Ty::Option(e) | Ty::Array(e, _) => self.owned(e),
            Ty::Result(a, b) => self.owned(a) || self.owned(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.owned(t)),
            Ty::Struct(id) => self.owned_s[*id],
            Ty::Enum(id) => self.owned_e[*id],
            _ => false,
        }
    }

    fn fresh(&self, e: &ir::Expr) -> bool {
        self.owned(&e.ty) && produces_new(self.p, e)
    }

    // ---------- types ----------

    fn mangle(&self, t: &Ty) -> String {
        match t {
            Ty::Int(k) => k.name().into(),
            Ty::F32 => "f32".into(),
            Ty::F64 => "f64".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "char".into(),
            Ty::Void | Ty::Never | Ty::Poison | Ty::Range(_) => "void".into(),
            Ty::Str => "str".into(),
            Ty::String => "String".into(),
            Ty::Error => "Error".into(),
            Ty::Slice(e) => format!("Slice_{}", self.mangle(e)),
            Ty::Array(e, n) => format!("Arr{}_{}", n, self.mangle(e)),
            Ty::List(e) => format!("List_{}", self.mangle(e)),
            Ty::Boxed(e) => format!("Box_{}", self.mangle(e)),
            Ty::Option(e) => format!("Opt_{}", self.mangle(e)),
            Ty::Result(a, b) => format!("Res_{}_{}", self.mangle(a), self.mangle(b)),
            Ty::Tuple(ts) => format!("Tup{}_{}", ts.len(), ts.iter().map(|t| self.mangle(t)).collect::<Vec<_>>().join("_")),
            Ty::Struct(id) => self.p.structs[*id].c_name.clone(),
            Ty::Enum(id) => self.p.enums[*id].name.clone(),
            Ty::Param(n) => format!("P{}", n),
            Ty::Any(i) => format!("any_{}", self.p.interfaces[*i].name),
            Ty::Fn(ps, r, m) => format!("Fn{}_{}{}_{}", ps.len(), m.mangle(), ps.iter().map(|t| self.mangle(t)).collect::<Vec<_>>().join("_"), self.mangle(r)),
            Ty::CFn(ps, r) => format!("CFn{}_{}_{}", ps.len(), ps.iter().map(|t| self.mangle(t)).collect::<Vec<_>>().join("_"), self.mangle(r)),
            Ty::Iter(_) => "iter".into(),
            Ty::Shared(e, _) => format!("Rc_{}", self.mangle(e)),
            Ty::Weak(e, _) => format!("Wk_{}", self.mangle(e)),
            Ty::Task(e) => format!("Task_{}", self.mangle(e)),
            Ty::Mutex(e) => format!("Mutex_{}", self.mangle(e)),
            Ty::Channel(e) => format!("Chan_{}", self.mangle(e)),
            Ty::RwLock(e) => format!("RwLock_{}", self.mangle(e)),
            Ty::Atomic(e) => format!("Atomic_{}", self.mangle(e)),
            Ty::Map(k, v) => format!("Map_{}_{}", self.mangle(k), self.mangle(v)),
            Ty::Set(e) => format!("Set_{}", self.mangle(e)),
            Ty::Ptr(e) => format!("Ptr_{}", self.mangle(e)),
            Ty::Arena => "Arena".into(),
            Ty::CNamed(n) => format!("C_{}", n.replace(' ', "_")),
            Ty::CString => "CString".into(),
        }
    }

    fn is_plain_enum(&self, id: usize) -> bool {
        self.p.enums[id].is_plain()
    }

    fn c_type(&mut self, t: &Ty) -> String {
        match t {
            Ty::Int(k) => k.c_name().into(),
            Ty::F32 => "float".into(),
            Ty::F64 => "double".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "uint32_t".into(),
            Ty::Void | Ty::Never | Ty::Poison | Ty::Range(_) => "void".into(),
            Ty::Str => "uni_str".into(),
            Ty::String => "uni_String".into(),
            Ty::Error => "uni_Error".into(),
            Ty::Slice(e) if **e == Ty::Str => "uni_Slice_str".into(),
            Ty::Struct(id) => {
                self.ensure_struct(*id);
                self.p.structs[*id].c_name.clone()
            }
            Ty::Enum(id) => {
                self.ensure_enum(*id);
                self.p.enums[*id].name.clone()
            }
            Ty::Boxed(e) if matches!(**e, Ty::Any(_)) => {
                let Ty::Any(i) = **e else { unreachable!() };
                self.any_box_type(i)
            }
            Ty::Boxed(e) => format!("{} *", self.c_type_ptr(e)),
            Ty::Param(_) | Ty::Any(_) | Ty::Iter(_) => "void".into(),
            Ty::Shared(e, _) | Ty::Weak(e, _) => format!("{} *", self.rc_type(e)),
            Ty::Task(_) => "uni_task *".into(),
            Ty::Mutex(_) => {
                self.uses_sync = true;
                "uni_mutex *".into()
            }
            Ty::Channel(_) => {
                self.uses_sync = true;
                "uni_chan *".into()
            }
            Ty::RwLock(_) => {
                self.uses_sync = true;
                "uni_rwlock *".into()
            }
            Ty::Atomic(_) => {
                self.uses_sync = true;
                "uni_atomic *".into()
            }
            Ty::Ptr(e) if matches!(**e, Ty::Never | Ty::Void) => "void *".into(),
            Ty::Ptr(e) => format!("{} *", self.c_type_ptr(e)),
            Ty::Arena => "uni_arena".into(),
            Ty::CNamed(n) => n.clone(),
            Ty::CFn(ps, r) => {
                // A typedef, since a C function pointer's type is written around its name.
                let name = format!("uni_{}", self.mangle(t));
                if !self.defined.contains(&name) {
                    let rt = self.c_type(r);
                    let pts: Vec<String> = ps.iter().map(|p| self.c_type(p)).collect();
                    let pts = if pts.is_empty() { "void".to_string() } else { pts.join(", ") };
                    self.defined.insert(name.clone());
                    self.fwd.push_str(&format!("typedef {} (*{})({});\n", rt, name, pts));
                }
                name
            }
            Ty::CString => "uni_String".into(),
            Ty::Option(e) if is_ptr_box(&e) => self.c_type(e),
            _ => {
                let name = format!("uni_{}", self.mangle(t));
                if !self.defined.contains(&name) {
                    self.define(&name, t);
                } else if self.declared_only.remove(&name) {
                    self.define_body(&name, t);
                }
                name
            }
        }
    }

    /// The C type for a pointee: user types only need their forward declaration, and so do
    /// the types made of others by value, whose definition can wait.
    fn c_type_ptr(&mut self, t: &Ty) -> String {
        match t {
            Ty::Struct(id) => self.p.structs[*id].c_name.clone(),
            Ty::Enum(id) if !self.is_plain_enum(*id) => self.p.enums[*id].name.clone(),
            Ty::Option(e) if is_ptr_box(e) => self.c_type(t),
            Ty::Tuple(_) | Ty::Option(_) | Ty::Result(..) | Ty::Array(..) => {
                let name = format!("uni_{}", self.mangle(t));
                if self.defined.insert(name.clone()) {
                    self.fwd.push_str(&format!("typedef struct {} {};\n", name, name));
                    self.declared_only.insert(name.clone());
                    self.pending_ptr.push((name.clone(), t.clone()));
                }
                name
            }
            _ => self.c_type(t),
        }
    }

    fn define(&mut self, name: &str, t: &Ty) {
        self.defined.insert(name.to_string());
        self.fwd.push_str(&format!("typedef struct {} {};\n", name, name));
        self.define_body(name, t);
    }

    fn define_body(&mut self, name: &str, t: &Ty) {
        let body = match t {
            Ty::Slice(e) => format!("{} *ptr; int64_t len;", self.c_type_ptr(e)),
            Ty::List(e) => format!("{} *ptr; int64_t len; int64_t cap;", self.c_type_ptr(e)),
            Ty::Map(k, v) => {
                self.uses_map = true;
                format!("uni_mapcore c; {} *keys; {} *vals;", self.c_type_ptr(k), self.c_type_ptr(v))
            }
            Ty::Set(e) => {
                self.uses_map = true;
                format!("uni_mapcore c; {} *keys; void *vals;", self.c_type_ptr(e))
            }
            Ty::Array(e, n) => format!("{} a[{}];", self.c_type(e), (*n).max(1)),
            Ty::Option(e) => format!("bool has; {} value;", self.c_type(e)),
            Ty::Result(a, b) => {
                let bt = self.c_type(b);
                if **a == Ty::Void {
                    format!("bool is_err; {} err;", bt)
                } else {
                    let at = self.c_type(a);
                    format!("bool is_err; union {{ {} ok; {} err; }};", at, bt)
                }
            }
            Ty::Tuple(ts) => {
                let mut s = String::new();
                for (i, t) in ts.iter().enumerate() {
                    let ct = self.c_type(t);
                    s.push_str(&format!("{} f{}; ", ct, i));
                }
                s
            }
            // A function or closure: the code, its captured variables, and how to free them.
            // A `mut` parameter is passed by address, as to a named function.
            Ty::Fn(ps, r, m) => {
                let rt = self.c_type(r);
                let mut args = vec!["void *".to_string()];
                for (i, p) in ps.iter().enumerate() {
                    let ct = self.c_type(p);
                    args.push(if m.get(i) == ParamMode::Mut { format!("{} *", ct) } else { ct });
                }
                format!("{} (*call)({}); void *env; void (*drop)(void *);", rt, args.join(", "))
            }
            _ => String::from("char unused;"),
        };
        self.defs.push_str(&format!("struct {} {{ {} }};\n", name, body));
    }

    fn ensure_struct(&mut self, id: usize) {
        if !self.user_done.insert(Ty::Struct(id)) {
            return;
        }
        let s = &self.p.structs[id];
        let mut body = String::new();
        for f in &s.fields {
            let ct = self.c_type(&f.ty);
            body.push_str(&format!("    {} {};\n", ct, field_name(&f.name)));
        }
        // A value with `drop` is live from its literal until it is moved or dropped: a moved
        // value is zeroed, and `drop` runs only on one that is still live.
        if s.has_drop() {
            body.push_str("    bool uni_live;\n");
        } else if s.fields.is_empty() {
            body.push_str("    char unused;\n");
        }
        self.defs.push_str(&format!("struct {} {{\n{}}};\n", s.c_name, body));
    }

    fn ensure_enum(&mut self, id: usize) {
        if !self.user_done.insert(Ty::Enum(id)) {
            return;
        }
        let e = &self.p.enums[id];
        if e.is_plain() {
            return; // emitted with the forward declarations
        }
        let tags: Vec<String> = e.variants.iter().map(|v| format!("{}_{}", e.name, v.name)).collect();
        let mut body = String::from("    uint32_t tag;\n    union {\n");
        for v in &e.variants {
            if v.fields.is_empty() {
                continue;
            }
            let mut fs = String::new();
            for f in &v.fields {
                let ct = self.c_type(&f.ty);
                fs.push_str(&format!("{} {}; ", ct, field_name(&f.name)));
            }
            body.push_str(&format!("        struct {{ {}}} {};\n", fs, v.name));
        }
        body.push_str("    } u;\n");
        if e.has_drop() {
            body.push_str("    bool uni_live;\n");
        }
        self.defs.push_str(&format!("enum {{ {} }};\nstruct {} {{\n{}}};\n", tags.join(", "), e.name, body));
    }

    // ---------- helpers ----------

    fn helper<F: FnOnce(&mut Self) -> String>(&mut self, name: &str, proto: String, body: F) -> String {
        if self.helpers.insert(name.to_string()) {
            if self.opts.dev {
                let key = format!("{}:{:x}", name, fnv(&proto));
                // A library of changed functions calls the helpers the running program has
                // through their cells (`dev_helpers`) rather than compiling them again.
                if let (Some(avail), Some(cast)) = (self.borrow, helper_cast(&proto, name)) {
                    if avail.contains(&key) {
                        let k = self.borrowed.len();
                        self.protos.push_str(&format!("#define {} (({})(*uni_h_v[{}]))\n", name, cast, k));
                        self.borrowed.push(key);
                        return name.to_string();
                    }
                }
                self.own_helpers.push((key, name.to_string()));
            }
            self.protos.push_str(&proto);
            self.protos.push_str(";\n");
            let b = body(self);
            self.helpers_out.push_str(&format!("{} {{\n{}}}\n\n", proto, b));
        }
        name.to_string()
    }

    /// The C function behind one `__objc` operation with these argument types and result
    /// (`check.rs`, `objc_intrinsic`). On Apple's systems it calls the Objective-C runtime,
    /// with selectors and classes looked up once and kept; elsewhere there is no runtime, and
    /// it stops the program.
    fn objc_helper(&mut self, op: &str, types: &[Ty], ret: &Ty) -> String {
        if self.helpers.insert("uni_objc_decls".into()) {
            self.protos.push_str(OBJC_DECLS);
        }
        let rt = if *ret == Ty::Void { "void".to_string() } else { self.c_type(ret) };
        let cts: Vec<String> = types.iter().map(|t| self.c_type(t)).collect();
        let mut h: u64 = 0xcbf29ce484222325;
        for b in format!("{}|{}|{}", op, rt, cts.join(",")).bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        let name = format!("uni_objc_{:016x}", h);
        let params: Vec<String> = cts.iter().enumerate().map(|(i, t)| format!("{} a{}", t, i)).collect();
        let proto = format!("static {} {}({})", rt, name, if params.is_empty() { "void".to_string() } else { params.join(", ") });
        let ret_kw = if *ret == Ty::Void { "" } else { "return " };
        let is_struct = matches!(ret, Ty::Struct(_) | Ty::CNamed(_));
        let fn_type = |first: &str, from: usize| -> String {
            let mut ps = vec![first.to_string(), "void *".to_string()];
            ps.extend(cts[from..].iter().cloned());
            format!("{} (*)({})", rt, ps.join(", "))
        };
        let rest = |from: usize| -> String { (from..cts.len()).map(|i| format!(", a{}", i)).collect() };
        // The program's own loop, turned by a host's, and whether this is an Apple system:
        // the same on every system, so outside the guard.
        match op {
            "loop:turn" => return self.helper(&name, proto, |_| "    return uni_loop_turn();\n".into()),
            "loop:fd" => return self.helper(&name, proto, |_| "    return uni_loop_wake_fd();\n".into()),
            "has:apple" => {
                return self.helper(&name, proto, |_| "#if defined(__APPLE__)\n    return 1;\n#else\n    return 0;\n#endif\n".into())
            }
            _ => {}
        }
        let missing = "    uni_trap(0, 0, \"the Objective-C runtime is only on Apple's systems\");\n";
        // The directive asks the linker for `-lobjc`; it sits in the function, which every
        // unit of a split build that calls the runtime has, rather than in the shared header.
        let mut body = String::from("#if defined(__APPLE__)\n    __asm__(\".linker_option \\\"-lobjc\\\"\");\n");
        let (kind, arg) = op.split_once(':').unwrap_or((op, ""));
        let lit = c_string(arg.as_bytes());
        match kind {
            "class" => {
                let (class, framework) = arg.split_once('@').unwrap_or((arg, ""));
                if !framework.is_empty() {
                    // The class's own symbol, which the framework defines: the linker then
                    // takes the framework the directive names, since something in it is used.
                    let decl = format!("uni_objc_cls_{}", class);
                    if self.helpers.insert(decl.clone()) {
                        self.protos.push_str(&format!("#if defined(__APPLE__)\nextern char {}[] __asm__(UNI_OBJC_SYM(\"OBJC_CLASS_$_{}\"));\n#endif\n", decl, class));
                    }
                    body.push_str(&format!("    __asm__(\".linker_option \\\"-framework\\\", \\\"{}\\\"\");\n    return (void *){};\n", framework, decl));
                }
                let lit = c_string(class.as_bytes());
                body.push_str(&format!(
                "    static void *c;\n    if (!c) {{\n        c = uni_objc_getClass({lit});\n        if (!c) uni_trap(0, 0, \"there is no Objective-C class %s\", {lit});\n    }}\n    return c;\n"
            ));
            }
            "sel" => body.push_str(&format!("    static void *s;\n    if (!s) s = uni_objc_sel_registerName({lit});\n    return s;\n")),
            "send" => {
                body.push_str(&format!("    static void *s;\n    if (!s) s = uni_objc_sel_registerName({lit});\n"));
                if is_struct {
                    body.push_str(&format!(
                        "#if defined(__x86_64__)\n    if (sizeof({rt}) > 16) return (({})uni_objc_msgSend_stret)(a0, s{});\n#endif\n",
                        fn_type("void *", 1),
                        rest(1)
                    ));
                }
                body.push_str(&format!("    {ret_kw}(({})uni_objc_msgSend)(a0, s{});\n", fn_type("void *", 1), rest(1)));
            }
            "super" => {
                let sel = c_string(arg.split_once('/').map(|(_, s)| s).unwrap_or(arg).as_bytes());
                body.push_str(&format!("    static void *s;\n    if (!s) s = uni_objc_sel_registerName({sel});\n"));
                body.push_str("    struct { void *receiver; void *super_class; } sup = { a0, uni_objc_class_getSuperclass(a1) };\n");
                body.push_str(&format!("    {ret_kw}(({})uni_objc_msgSendSuper)(&sup, s{});\n", fn_type("void *", 2), rest(2)));
            }
            "fields" | "set_fields" => {
                body.push_str("    static long off = -1;\n    if (off < 0) off = uni_objc_ivar_getOffset(uni_objc_class_getInstanceVariable(a1, \"uni_fields\"));\n");
                if kind == "fields" {
                    body.push_str("    return *(void **)((char *)a0 + off);\n");
                } else {
                    body.push_str("    *(void **)((char *)a0 + off) = a2;\n");
                }
            }
            _ => {
                // `rt:NAME@Framework`: a C function of a framework, which the linker is asked for.
                let (func, framework) = arg.split_once('@').unwrap_or((arg, ""));
                if !framework.is_empty() {
                    body.push_str(&format!("    __asm__(\".linker_option \\\"-framework\\\", \\\"{}\\\"\");\n", framework));
                }
                let decl = format!("uni_objc_rt_{}", func);
                if self.helpers.insert(decl.clone()) {
                    self.protos.push_str(&format!("#if defined(__APPLE__)\nextern void {}(void) __asm__(UNI_OBJC_SYM(\"{}\"));\n#endif\n", decl, func));
                }
                let ps = if cts.is_empty() { "void".to_string() } else { cts.join(", ") };
                let call: Vec<String> = (0..cts.len()).map(|i| format!("a{}", i)).collect();
                body.push_str(&format!("    {ret_kw}(({rt} (*)({ps})){decl})({});\n", call.join(", ")));
            }
        }
        body.push_str("#else\n");
        for i in 0..cts.len() {
            body.push_str(&format!("    (void)a{};\n", i));
        }
        body.push_str(missing);
        body.push_str("#endif\n");
        self.helper(&name, proto, move |_| body)
    }

    fn drop_stmt(&mut self, t: &Ty, ptr: &str) -> String {
        if !self.owned(t) {
            return String::new();
        }
        let f = self.drop_fn(t);
        format!("{}({});", f, ptr)
    }

    fn drop_fn(&mut self, t: &Ty) -> String {
        if *t == Ty::String || *t == Ty::CString {
            return "uni_string_drop".into();
        }
        if let Ty::Task(_) = t {
            return "uni_task_drop".into();
        }
        if let Ty::Mutex(_) = t {
            self.uses_sync = true;
            return "uni_mutex_drop".into();
        }
        if let Ty::Channel(_) = t {
            self.uses_sync = true;
            return "uni_chan_drop".into();
        }
        if let Ty::RwLock(_) = t {
            self.uses_sync = true;
            return "uni_rwlock_drop".into();
        }
        if let Ty::Atomic(_) = t {
            self.uses_sync = true;
            return "uni_atomic_drop".into();
        }
        if let Ty::Boxed(b) = t {
            if matches!(**b, Ty::Any(_)) {
                let name = format!("uni_drop_{}", self.mangle(t));
                let ct = self.c_type(t);
                return self.helper(&name, format!("static void {}({} *x)", name, ct), |_| {
                    "    if (x->data) { x->vt->drop(x->data); free(x->data); }\n".into()
                });
            }
        }
        if let Ty::Option(inner) = t {
            if is_ptr_box(&inner) {
                return self.drop_fn(inner);
            }
        }
        if let Ty::Boxed(inner) = t {
            // Two functions, shaped so that freeing a tree of boxes costs what hand-written C
            // does: the test for an empty box is inlined where the box is dropped, and one
            // function drops a value and frees its own box, calling itself for the boxes
            // inside. (The value's own drop function is inlined into it; `noinline` keeps the
            // C compiler from folding the recursion the other way round.)
            let inner = (**inner).clone();
            let m = self.mangle(t);
            let (name, free_name) = (format!("uni_drop_{}", m), format!("uni_free_{}", m));
            if self.helpers.insert(name.clone()) {
                let ct = self.c_type(t);
                self.protos.push_str(&format!("static inline void {}({} *x);\nstatic __attribute__((noinline)) void {}({} p);\n", name, ct, free_name, ct));
                let d = self.drop_stmt(&inner, "p");
                // A chain of boxes, as a linked list is, is freed in a loop along the box it
                // ends in, taken out before the rest is dropped: a call for each box would use
                // the stack in proportion to the chain, and a million boxes overflowed it.
                let body = match self.chain_drop(t, &inner, "(*p)") {
                    Some(dc) => format!("    do {{\n        {ct} next = NULL;\n        {dc}\n        free(p);\n        p = next;\n    }} while (p);\n", ct = ct, dc = dc),
                    None => format!("    {} free(p);\n", d),
                };
                self.helpers_out.push_str(&format!(
                    "static __attribute__((noinline)) void {free}({ct} p) {{\n{body}}}\n\nstatic inline void {name}({ct} *x) {{\n    {ct} p = *x;\n    if (p) {free}(p);\n}}\n\n",
                    free = free_name,
                    ct = ct,
                    body = body,
                    name = name
                ));
            }
            return name;
        }
        let name = format!("uni_drop_{}", self.mangle(t));
        let ct = self.c_type(t);
        let proto = format!("static void {}({} *x)", name, ct);
        let t = t.clone();
        self.helper(&name, proto, move |g| {
            let mut b = String::new();
            match &t {
                Ty::Error => b.push_str("    uni_string_drop(&x->message);\n"),
                Ty::Fn(..) => b.push_str("    if (x->drop) x->drop(x->env);\n"),
                // A chain of handles each holding the last one to the next is freed in a loop,
                // as a chain of boxes is (above).
                Ty::Shared(e, _) if g.atomic_types.contains(e) => {
                    let d = g.drop_stmt(e, "&p->value");
                    let free = if g.has_weak(e) { "if (__atomic_sub_fetch(&p->weak, 1, __ATOMIC_ACQ_REL) == 0) free(p);" } else { "free(p);" };
                    match g.chain_drop(&t, e, "p->value") {
                        Some(dc) => b.push_str(&format!("    __typeof__(*x) p = *x;\n    while (p && __atomic_sub_fetch(&p->strong, 1, __ATOMIC_ACQ_REL) == 0) {{\n        __typeof__(*x) next = NULL;\n        {}\n        {}\n        p = next;\n    }}\n", dc, free)),
                        None => b.push_str(&format!("    __typeof__(*x) p = *x;\n    if (p && __atomic_sub_fetch(&p->strong, 1, __ATOMIC_ACQ_REL) == 0) {{ {} {} }}\n", d, free)),
                    }
                }
                Ty::Shared(e, _) => {
                    let d = g.drop_stmt(e, "&p->value");
                    let free = if g.has_weak(e) { "if (--p->weak == 0) free(p);" } else { "free(p);" };
                    match g.chain_drop(&t, e, "p->value") {
                        Some(dc) => b.push_str(&format!("    __typeof__(*x) p = *x;\n    while (p && --p->strong == 0) {{\n        __typeof__(*x) next = NULL;\n        {}\n        {}\n        p = next;\n    }}\n", dc, free)),
                        None => b.push_str(&format!("    __typeof__(*x) p = *x;\n    if (p && --p->strong == 0) {{ {} {} }}\n", d, free)),
                    }
                }
                Ty::Weak(e, _) if g.atomic_types.contains(e) => {
                    b.push_str("    __typeof__(*x) p = *x;\n    if (p && __atomic_sub_fetch(&p->weak, 1, __ATOMIC_ACQ_REL) == 0 && __atomic_load_n(&p->strong, __ATOMIC_ACQUIRE) == 0) free(p);\n")
                }
                Ty::Weak(..) => b.push_str("    __typeof__(*x) p = *x;\n    if (p && --p->weak == 0 && p->strong == 0) free(p);\n"),
                Ty::List(e) => {
                    if g.owned(e) {
                        let d = g.drop_stmt(e, "&x->ptr[i]");
                        b.push_str(&format!("    for (int64_t i = 0; i < x->len; i++) {}\n", d));
                    }
                    b.push_str("    free(x->ptr);\n");
                }
                Ty::Boxed(_) => unreachable!("boxes have their own drop functions"),
                Ty::Map(..) | Ty::Set(_) => {
                    let (k, v) = map_parts(&t);
                    let dk = g.drop_stmt(&k, "&x->keys[e]");
                    let dv = v.as_ref().map(|v| g.drop_stmt(v, "&x->vals[e]")).unwrap_or_default();
                    if !dk.is_empty() || !dv.is_empty() {
                        b.push_str(&format!("    for (int64_t e = 0; e < x->c.used; e++) if (x->c.hashes[e]) {{ {} {} }}\n", dk, dv));
                    }
                    b.push_str("    uni_map_free(&x->c, x->keys, x->vals);\n    memset(x, 0, sizeof *x);\n");
                }
                Ty::Option(e) => {
                    let d = g.drop_stmt(e, "&x->value");
                    b.push_str(&format!("    if (x->has) {{ {} }}\n", d));
                }
                Ty::Result(a, e) => {
                    let da = if **a == Ty::Void { String::new() } else { g.drop_stmt(a, "&x->ok") };
                    let de = g.drop_stmt(e, "&x->err");
                    b.push_str(&format!("    if (x->is_err) {{ {} }} else {{ {} }}\n", de, da));
                }
                Ty::Tuple(ts) => {
                    for (i, t) in ts.iter().enumerate() {
                        let d = g.drop_stmt(t, &format!("&x->f{}", i));
                        if !d.is_empty() {
                            b.push_str(&format!("    {}\n", d));
                        }
                    }
                }
                Ty::Array(e, n) => {
                    let d = g.drop_stmt(e, "&x->a[i]");
                    b.push_str(&format!("    for (int64_t i = 0; i < {}; i++) {}\n", n, d));
                }
                Ty::Struct(id) => {
                    if let Some(f) = g.p.structs[*id].drop_fn {
                        b.push_str(&g.user_drop(f));
                    }
                    let fields = g.p.structs[*id].fields.clone();
                    for f in &fields {
                        let d = g.drop_stmt(&f.ty, &format!("&x->{}", field_name(&f.name)));
                        if !d.is_empty() {
                            b.push_str(&format!("    {}\n", d));
                        }
                    }
                }
                Ty::Enum(id) => {
                    let e = g.p.enums[*id].clone();
                    if let Some(f) = e.drop_fn {
                        b.push_str(&g.user_drop(f));
                    }
                    b.push_str("    switch (x->tag) {\n");
                    for v in &e.variants {
                        let mut ds = String::new();
                        for f in &v.fields {
                            ds.push_str(&g.drop_stmt(&f.ty, &format!("&x->u.{}.{}", v.name, field_name(&f.name))));
                        }
                        if !ds.is_empty() {
                            b.push_str(&format!("    case {}_{}: {} break;\n", e.name, v.name, ds));
                        }
                    }
                    b.push_str("    default: break;\n    }\n");
                }
                _ => {}
            }
            b
        })
    }

    /// For freeing a chain of `t` (a box or a `shared` handle of `inner`) in a loop: C that drops
    /// `value` (the `inner` the handle points to) but for its link to the next, which it moves
    /// into `next`. The link is the one field of type `t` or `t?` of a struct, or of each variant
    /// of an enum. None when `inner` has no such field, or has its own `drop`, which must see the
    /// value whole, or has two, as a tree does: its depth is usually the logarithm of its size,
    /// and freeing each node before its last child changed the order the allocator hands memory
    /// back in, which made building and walking the next tree slower.
    fn chain_drop(&mut self, t: &Ty, inner: &Ty, value: &str) -> Option<String> {
        let is_link = |f: &Ty| f == t || matches!(f, Ty::Option(o) if **o == *t);
        match inner {
            Ty::Struct(id) => {
                let st = &self.p.structs[*id];
                if st.drop_fn.is_some() {
                    return None;
                }
                let fields = st.fields.clone();
                if fields.iter().filter(|f| is_link(&f.ty)).count() != 1 {
                    return None;
                }
                let link = fields.iter().position(|f| is_link(&f.ty))?;
                let mut b = format!("next = {}.{};", value, field_name(&fields[link].name));
                for (i, f) in fields.iter().enumerate() {
                    if i != link {
                        let d = self.drop_stmt(&f.ty, &format!("&{}.{}", value, field_name(&f.name)));
                        if !d.is_empty() {
                            b.push(' ');
                            b.push_str(&d);
                        }
                    }
                }
                Some(b)
            }
            Ty::Enum(id) => {
                let en = self.p.enums[*id].clone();
                let links = |v: &ir::VariantDef| v.fields.iter().filter(|f| is_link(&f.ty)).count();
                if en.drop_fn.is_some() || !en.variants.iter().any(|v| links(v) == 1) || en.variants.iter().any(|v| links(v) > 1) {
                    return None;
                }
                let mut b = format!("switch ({}.tag) {{ ", value);
                for v in &en.variants {
                    let link = v.fields.iter().rposition(|f| is_link(&f.ty));
                    let mut case = String::new();
                    for (i, f) in v.fields.iter().enumerate() {
                        let place = format!("{}.u.{}.{}", value, v.name, field_name(&f.name));
                        if Some(i) == link {
                            case.push_str(&format!("next = {}; ", place));
                        } else {
                            let d = self.drop_stmt(&f.ty, &format!("&{}", place));
                            if !d.is_empty() {
                                case.push_str(&d);
                                case.push(' ');
                            }
                        }
                    }
                    if !case.is_empty() {
                        b.push_str(&format!("case {}_{}: {}break; ", en.name, v.name, case));
                    }
                }
                b.push_str("default: break; }");
                Some(b)
            }
            _ => None,
        }
    }

    /// Whether dropping a value of type `t` may run a `drop` method of the program's, or code
    /// that may (a closure's environment, a value behind `any`). `seen` holds the types being
    /// looked at, for recursive ones.
    fn drop_runs_code(&self, t: &Ty, seen: &mut Vec<Ty>) -> bool {
        if seen.contains(t) {
            return false;
        }
        match t {
            Ty::Fn(..) | Ty::Task(_) => true,
            Ty::Boxed(e) if matches!(**e, Ty::Any(_)) => true,
            Ty::List(e) | Ty::Array(e, _) | Ty::Option(e) | Ty::Boxed(e) | Ty::Shared(e, _) | Ty::Mutex(e) | Ty::RwLock(e) | Ty::Channel(e) => self.drop_runs_code(e, seen),
            Ty::Result(a, b) => self.drop_runs_code(a, seen) || self.drop_runs_code(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.drop_runs_code(t, seen)),
            Ty::Map(..) | Ty::Set(_) => {
                let (k, v) = map_parts(t);
                self.drop_runs_code(&k, seen) || v.is_some_and(|v| self.drop_runs_code(&v, seen))
            }
            Ty::Struct(id) => {
                let st = &self.p.structs[*id];
                if st.drop_fn.is_some() {
                    return true;
                }
                seen.push(t.clone());
                st.fields.iter().any(|f| self.drop_runs_code(&f.ty, seen))
            }
            Ty::Enum(id) => {
                let en = &self.p.enums[*id];
                if en.drop_fn.is_some() {
                    return true;
                }
                seen.push(t.clone());
                en.variants.iter().any(|v| v.fields.iter().any(|f| self.drop_runs_code(&f.ty, seen)))
            }
            _ => false,
        }
    }

    /// The start of the drop function of a type with `drop`: its `drop` runs once, while the
    /// value is whole, and then its fields are dropped.
    fn user_drop(&mut self, f: usize) -> String {
        self.need(f);
        let name = self.p.fns[f].c_name.clone();
        format!("    if (!x->uni_live) return;\n    x->uni_live = false;\n    uni_no_contain++;\n    {}(x);\n    uni_no_contain--;\n", name)
    }

    fn copy_expr(&mut self, t: &Ty, v: &str) -> String {
        if !self.owned(t) {
            return v.to_string();
        }
        if *t == Ty::String {
            return format!("uni_string_copy({})", v);
        }
        if *t == Ty::CString {
            return format!("uni_str_to_c(uni_as_str({}))", v);
        }
        let f = self.copy_fn(t);
        format!("{}({})", f, v)
    }

    fn copy_fn(&mut self, t: &Ty) -> String {
        let name = format!("uni_copy_{}", self.mangle(t));
        let ct = self.c_type(t);
        if let Ty::Boxed(b) = t {
            if matches!(**b, Ty::Any(_)) {
                return self.helper(&name, format!("static {} {}({} x)", ct, name, ct), |_| {
                    "    if (x.data) x.data = x.vt->copy(x.data);\n    return x;\n".into()
                });
            }
        }
        let proto = format!("static {} {}({} x)", ct, name, ct);
        // A type with `drop` is copied by its own `copy`.
        let own_copy = match t {
            Ty::Struct(id) => self.p.structs[*id].copy_fn,
            Ty::Enum(id) => self.p.enums[*id].copy_fn,
            _ => None,
        };
        if let Some(f) = own_copy {
            self.need(f);
            let fname = self.p.fns[f].c_name.clone();
            let by_ref = self.p.fns[f].params.first().map(|&p| self.p.fns[f].locals[p].by_ref).unwrap_or(false);
            let arg = if by_ref { "&x" } else { "x" };
            return self.helper(&name, proto, move |_| format!("    return {}({});\n", fname, arg));
        }
        let t = t.clone();
        self.helper(&name, proto, move |g| {
            let mut b = String::new();
            match &t {
                Ty::Error => b.push_str("    x.message = uni_string_copy(x.message);\n"),
                // Inside a copied value, a handle is copied: the copy shares the object.
                Ty::Shared(e, _) => {
                    let inc = g.rc_helper("inc", e);
                    b.push_str(&format!("    return {}(x);\n", inc));
                    return b;
                }
                Ty::Weak(e, _) => {
                    let w = g.rc_helper("weak", e);
                    b.push_str(&format!("    return {}(x);\n", w));
                    return b;
                }
                // Copies of a mutex or channel share it.
                Ty::Mutex(_) => return "    return uni_mutex_inc(x);\n".into(),
                Ty::Channel(_) => return "    return uni_chan_inc(x);\n".into(),
                Ty::RwLock(_) => return "    return uni_rwlock_inc(x);\n".into(),
                Ty::Atomic(_) => return "    return uni_atomic_inc(x);\n".into(),
                Ty::List(e) => {
                    let ct = g.c_type(&t);
                    let c = g.copy_expr(e, "x.ptr[i]");
                    b.push_str(&format!(
                        "    {} r = {{0}};\n    if (x.len > 0) {{ r.ptr = uni_alloc(sizeof *r.ptr * (size_t)x.len); r.cap = x.len; }}\n    for (int64_t i = 0; i < x.len; i++) r.ptr[i] = {};\n    r.len = x.len;\n    return r;\n",
                        ct, c
                    ));
                    return b;
                }
                Ty::Map(..) | Ty::Set(_) => {
                    let (k, v) = map_parts(&t);
                    let ct = g.c_type(&t);
                    let ck = g.copy_expr(&k, "x.keys[e]");
                    let (vs, cv) = match &v {
                        Some(v) => ("sizeof *r.vals".to_string(), format!(" r.vals[i] = {};", g.copy_expr(v, "x.vals[e]"))),
                        None => ("0".to_string(), String::new()),
                    };
                    b.push_str(&format!(
                        "    {} r = {{0}};\n    for (int64_t e = 0; e < x.c.used; e++) {{\n        if (!x.c.hashes[e]) continue;\n        int64_t i = uni_map_add(&r.c, (void **)&r.keys, sizeof *r.keys, (void **)&r.vals, {}, x.c.hashes[e]);\n        r.keys[i] = {};{}\n    }}\n    return r;\n",
                        ct, vs, ck, cv
                    ));
                    return b;
                }
                Ty::Boxed(e) => {
                    let et = g.c_type_ptr(e);
                    let c = g.copy_expr(e, "*x");
                    b.push_str(&format!("    if (!x) return NULL;\n    {} *p = uni_alloc(sizeof *p);\n    *p = {};\n    return p;\n", et, c));
                    return b;
                }
                Ty::Option(e) => {
                    if is_ptr_box(&e) {
                        let c = g.copy_expr(e, "x");
                        b.push_str(&format!("    return {};\n", c));
                        return b;
                    }
                    let c = g.copy_expr(e, "x.value");
                    b.push_str(&format!("    if (x.has) x.value = {};\n", c));
                }
                Ty::Result(a, e) => {
                    let ce = g.copy_expr(e, "x.err");
                    let ca = if **a == Ty::Void { String::new() } else { format!("x.ok = {};", g.copy_expr(a, "x.ok")) };
                    b.push_str(&format!("    if (x.is_err) x.err = {}; else {{ {} }}\n", ce, ca));
                }
                Ty::Tuple(ts) => {
                    for (i, t) in ts.iter().enumerate() {
                        if g.owned(t) {
                            let c = g.copy_expr(t, &format!("x.f{}", i));
                            b.push_str(&format!("    x.f{} = {};\n", i, c));
                        }
                    }
                }
                Ty::Array(e, n) => {
                    let c = g.copy_expr(e, "x.a[i]");
                    b.push_str(&format!("    for (int64_t i = 0; i < {}; i++) x.a[i] = {};\n", n, c));
                }
                Ty::Struct(id) => {
                    let fields = g.p.structs[*id].fields.clone();
                    for f in &fields {
                        if g.owned(&f.ty) {
                            let n = field_name(&f.name);
                            let c = g.copy_expr(&f.ty, &format!("x.{}", n));
                            b.push_str(&format!("    x.{} = {};\n", n, c));
                        }
                    }
                }
                Ty::Enum(id) => {
                    let e = g.p.enums[*id].clone();
                    b.push_str("    switch (x.tag) {\n");
                    for v in &e.variants {
                        let mut cs = String::new();
                        for f in &v.fields {
                            if g.owned(&f.ty) {
                                let path = format!("x.u.{}.{}", v.name, field_name(&f.name));
                                let c = g.copy_expr(&f.ty, &path);
                                cs.push_str(&format!("{} = {}; ", path, c));
                            }
                        }
                        if !cs.is_empty() {
                            b.push_str(&format!("    case {}_{}: {}break;\n", e.name, v.name, cs));
                        }
                    }
                    b.push_str("    default: break;\n    }\n");
                }
                _ => {}
            }
            b.push_str("    return x;\n");
            b
        })
    }

    fn eq_expr(&mut self, t: &Ty, a: &str, b: &str) -> String {
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Ptr(_) | Ty::CFn(..) => format!("({} == {})", a, b),
            Ty::Enum(id) if self.is_plain_enum(*id) => format!("({} == {})", a, b),
            Ty::Str => format!("uni_str_eq({}, {})", a, b),
            Ty::String => format!("uni_str_eq(uni_as_str({}), uni_as_str({}))", a, b),
            Ty::Void => "true".into(),
            _ => {
                let f = self.eq_fn(t);
                format!("{}({}, {})", f, a, b)
            }
        }
    }

    fn eq_fn(&mut self, t: &Ty) -> String {
        let name = format!("uni_eq_{}", self.mangle(t));
        let ct = self.c_type(t);
        let proto = format!("static bool {}({} a, {} b)", name, ct, ct);
        let t = t.clone();
        self.helper(&name, proto, move |g| {
            let body = match &t {
                Ty::Error => "    return uni_str_eq(uni_as_str(a.message), uni_as_str(b.message));\n".to_string(),
                Ty::List(e) | Ty::Slice(e) => {
                    let c = g.eq_expr(e, "a.ptr[i]", "b.ptr[i]");
                    format!("    if (a.len != b.len) return false;\n    for (int64_t i = 0; i < a.len; i++) if (!{}) return false;\n    return true;\n", c)
                }
                Ty::Array(e, n) => {
                    let c = g.eq_expr(e, "a.a[i]", "b.a[i]");
                    format!("    for (int64_t i = 0; i < {}; i++) if (!{}) return false;\n    return true;\n", n, c)
                }
                Ty::Boxed(e) => {
                    let c = g.eq_expr(e, "(*a)", "(*b)");
                    format!("    return {};\n", c)
                }
                Ty::Shared(e, _) => {
                    let c = g.eq_expr(e, "a->value", "b->value");
                    format!("    return a == b || {};\n", c)
                }
                Ty::Option(e) => {
                    if e.is_ptr_like() {
                        let c = g.eq_expr(e, "a", "b");
                        format!("    if (!a || !b) return a == b;\n    return {};\n", c)
                    } else {
                        let c = g.eq_expr(e, "a.value", "b.value");
                        format!("    if (a.has != b.has) return false;\n    return !a.has || {};\n", c)
                    }
                }
                Ty::Result(v, e) => {
                    let ce = g.eq_expr(e, "a.err", "b.err");
                    let cv = if **v == Ty::Void { "true".to_string() } else { g.eq_expr(v, "a.ok", "b.ok") };
                    format!("    if (a.is_err != b.is_err) return false;\n    return a.is_err ? {} : {};\n", ce, cv)
                }
                Ty::Tuple(ts) => {
                    let mut parts = vec![];
                    for (i, t) in ts.iter().enumerate() {
                        parts.push(g.eq_expr(t, &format!("a.f{}", i), &format!("b.f{}", i)));
                    }
                    format!("    return {};\n", if parts.is_empty() { "true".into() } else { parts.join(" && ") })
                }
                Ty::Struct(id) => {
                    let fields = g.p.structs[*id].fields.clone();
                    let mut parts = vec![];
                    for f in &fields {
                        let n = field_name(&f.name);
                        parts.push(g.eq_expr(&f.ty, &format!("a.{}", n), &format!("b.{}", n)));
                    }
                    format!("    return {};\n", if parts.is_empty() { "true".into() } else { parts.join(" && ") })
                }
                Ty::Enum(id) => {
                    let e = g.p.enums[*id].clone();
                    let mut s = String::from("    if (a.tag != b.tag) return false;\n    switch (a.tag) {\n");
                    for v in &e.variants {
                        let mut parts = vec![];
                        for f in &v.fields {
                            let n = field_name(&f.name);
                            parts.push(g.eq_expr(&f.ty, &format!("a.u.{}.{}", v.name, n), &format!("b.u.{}.{}", v.name, n)));
                        }
                        if !parts.is_empty() {
                            s.push_str(&format!("    case {}_{}: return {};\n", e.name, v.name, parts.join(" && ")));
                        }
                    }
                    s.push_str("    default: return true;\n    }\n");
                    s
                }
                _ => "    return true;\n".into(),
            };
            body
        })
    }

    fn lit_write(o: &str, s: &str) -> String {
        format!("uni_write({}, {}, {});", o, c_string(s.as_bytes()), s.len())
    }

    /// A C statement that writes `v` (of type `t`) to the `uni_out *` `o`.
    fn fmt_stmt(&mut self, t: &Ty, o: &str, v: &str, nested: &str) -> String {
        match t {
            Ty::Int(k) if k.signed() => format!("uni_fmt_i64({}, (int64_t)({}));", o, v),
            Ty::Int(_) => format!("uni_fmt_u64({}, (uint64_t)({}));", o, v),
            Ty::F64 => format!("uni_fmt_f64({}, {});", o, v),
            Ty::F32 => format!("uni_fmt_f32({}, {});", o, v),
            Ty::Bool => format!("uni_fmt_bool({}, {});", o, v),
            Ty::Char => format!("uni_fmt_char({}, {}, {});", o, v, nested),
            Ty::Str => format!("uni_fmt_str({}, {}, {});", o, v, nested),
            Ty::String | Ty::CString => format!("uni_fmt_str({}, uni_as_str({}), {});", o, v, nested),
            Ty::Void | Ty::Never | Ty::Poison | Ty::Range(_) => format!("(void)({});", v),
            _ => {
                let f = self.fmt_fn(t);
                format!("{}({}, {}, {});", f, o, v, nested)
            }
        }
    }

    /// Whether writing a value of type `t` runs only the runtime's own code: no `display`
    /// method of the program's. `seen` holds the types being looked at, for recursive ones.
    fn fmt_pure(&self, t: &Ty, seen: &mut Vec<Ty>) -> bool {
        if seen.contains(t) {
            return true;
        }
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Str | Ty::String | Ty::CString | Ty::Error | Ty::Ptr(_) => true,
            Ty::Void | Ty::Never | Ty::Poison | Ty::Range(_) => true,
            Ty::Boxed(e) if matches!(**e, Ty::Any(_)) => false,
            Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) | Ty::Option(e) | Ty::Boxed(e) | Ty::Shared(e, _) => self.fmt_pure(e, seen),
            Ty::Result(a, b) => self.fmt_pure(a, seen) && self.fmt_pure(b, seen),
            Ty::Tuple(ts) => ts.iter().all(|t| self.fmt_pure(t, seen)),
            Ty::Map(..) | Ty::Set(_) => {
                let (k, v) = map_parts(t);
                self.fmt_pure(&k, seen) && v.is_none_or(|v| self.fmt_pure(&v, seen))
            }
            Ty::Struct(id) => {
                let st = &self.p.structs[*id];
                if st.display_fn.is_some() {
                    return false;
                }
                seen.push(t.clone());
                st.fields.iter().all(|f| self.fmt_pure(&f.ty, seen))
            }
            Ty::Enum(id) => {
                let en = &self.p.enums[*id];
                if en.display_fn.is_some() {
                    return false;
                }
                seen.push(t.clone());
                en.variants.iter().all(|v| v.fields.iter().all(|f| self.fmt_pure(&f.ty, seen)))
            }
            _ => false,
        }
    }

    fn fmt_fn(&mut self, t: &Ty) -> String {
        let name = format!("uni_fmt_{}", self.mangle(t));
        let ct = self.c_type(t);
        if let Ty::Boxed(b) = t {
            if matches!(**b, Ty::Any(_)) {
                return self.helper(&name, format!("static void {}(uni_out *o, {} x, bool nested)", name, ct), |_| {
                    "    if (x.data) x.vt->fmt(o, x.data, nested);\n".into()
                });
            }
        }
        let proto = format!("static void {}(uni_out *o, {} x, bool nested)", name, ct);
        let t = t.clone();
        // `implements Display`: the type's own `display` method says how it prints.
        let display = match &t {
            Ty::Struct(id) => self.p.structs[*id].display_fn,
            Ty::Enum(id) => self.p.enums[*id].display_fn,
            _ => None,
        };
        if let Some(f) = display {
            self.need(f);
            let fname = self.p.fns[f].c_name.clone();
            let by_ref = self.p.fns[f].params.first().map(|&p| self.p.fns[f].locals[p].by_ref).unwrap_or(false);
            let arg = if by_ref { "&x" } else { "x" };
            return self.helper(&name, proto, move |_| {
                format!("    (void)nested;\n    uni_String s = {}({});\n    uni_write_str(o, uni_as_str(s));\n    uni_string_drop(&s);\n", fname, arg)
            });
        }
        self.helper(&name, proto, move |g| {
            let mut b = String::from("    (void)nested;\n");
            let w = |s: &str| format!("    {}\n", Gen::lit_write("o", s));
            match &t {
                Ty::Fn(..) => b.push_str(&w("fn")),
                Ty::Weak(..) => b.push_str(&w("weak")),
                Ty::Task(_) => b.push_str(&w("task")),
                Ty::Mutex(_) => b.push_str(&w("Mutex")),
                Ty::Channel(_) => b.push_str(&w("Channel")),
                Ty::RwLock(_) => b.push_str(&w("RwLock")),
                Ty::Atomic(_) => b.push_str(&w("Atomic")),
                Ty::Arena => b.push_str(&w("Arena")),
                Ty::Ptr(_) | Ty::CFn(..) => b.push_str(&format!("    if (!x) {} else {{ {} uni_fmt_hex(o, (uint64_t)(uintptr_t)x); }}\n", Gen::lit_write("o", "null"), Gen::lit_write("o", "0x"))),
                Ty::Shared(e, _) => {
                    let f = g.fmt_stmt(e, "o", "x->value", "nested");
                    b.push_str(&format!("    {}\n", f));
                }
                Ty::Error => {
                    b.push_str(&w("Error { message: "));
                    b.push_str("    uni_fmt_str(o, uni_as_str(x.message), true);\n");
                    b.push_str(&w(" }"));
                }
                Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => {
                    let (ptr, len) = match &t {
                        Ty::Array(_, n) => ("x.a".to_string(), n.to_string()),
                        _ => ("x.ptr".to_string(), "x.len".to_string()),
                    };
                    let f = g.fmt_stmt(e, "o", &format!("{}[i]", ptr), "true");
                    b.push_str(&w("["));
                    b.push_str(&format!("    for (int64_t i = 0; i < {}; i++) {{\n        if (i) {}\n        {}\n    }}\n", len, Gen::lit_write("o", ", "), f));
                    b.push_str(&w("]"));
                }
                Ty::Boxed(e) => {
                    let f = g.fmt_stmt(e, "o", "(*x)", "nested");
                    b.push_str(&format!("    {}\n", f));
                }
                Ty::Map(..) | Ty::Set(_) => {
                    let (k, v) = map_parts(&t);
                    let fk = g.fmt_stmt(&k, "o", "x.keys[e]", "true");
                    let fv = match &v {
                        Some(v) => format!(" {} {}", Gen::lit_write("o", ": "), g.fmt_stmt(v, "o", "x.vals[e]", "true")),
                        None => String::new(),
                    };
                    b.push_str(&w("{"));
                    b.push_str(&format!(
                        "    bool first = true;\n    for (int64_t e = 0; e < x.c.used; e++) {{\n        if (!x.c.hashes[e]) continue;\n        if (!first) {}\n        first = false;\n        {}{}\n    }}\n",
                        Gen::lit_write("o", ", "), fk, fv
                    ));
                    b.push_str(&w("}"));
                }
                Ty::Option(e) => {
                    let (has, val) = if is_ptr_box(&e) { ("x != NULL", "x") } else { ("x.has", "x.value") };
                    let f = g.fmt_stmt(e, "o", val, "true");
                    b.push_str(&format!(
                        "    if ({}) {{\n        {}\n        {}\n        {}\n    }} else {{\n        {}\n    }}\n",
                        has,
                        Gen::lit_write("o", "Some("),
                        f,
                        Gen::lit_write("o", ")"),
                        Gen::lit_write("o", "None")
                    ));
                }
                Ty::Result(v, e) => {
                    let fe = g.fmt_stmt(e, "o", "x.err", "true");
                    let fv = if **v == Ty::Void { String::new() } else { g.fmt_stmt(v, "o", "x.ok", "true") };
                    b.push_str(&format!(
                        "    if (x.is_err) {{\n        {}\n        {}\n    }} else {{\n        {}\n        {}\n    }}\n        {}\n",
                        Gen::lit_write("o", "Err("),
                        fe,
                        Gen::lit_write("o", "Ok("),
                        fv,
                        Gen::lit_write("o", ")")
                    ));
                }
                Ty::Tuple(ts) => {
                    b.push_str(&w("("));
                    for (i, t) in ts.iter().enumerate() {
                        if i > 0 {
                            b.push_str(&w(", "));
                        }
                        let f = g.fmt_stmt(t, "o", &format!("x.f{}", i), "true");
                        b.push_str(&format!("    {}\n", f));
                    }
                    b.push_str(&w(")"));
                }
                Ty::Struct(id) => {
                    let s = &g.p.structs[*id];
                    if s.fields.is_empty() {
                        b.push_str(&w(&s.name));
                    } else {
                        b.push_str(&w(&format!("{} {{ ", s.name)));
                        for (i, f) in s.fields.iter().enumerate() {
                            let sep = if i > 0 { ", " } else { "" };
                            b.push_str(&w(&format!("{}{}: ", sep, f.name)));
                            let fs = g.fmt_stmt(&f.ty, "o", &format!("x.{}", field_name(&f.name)), "true");
                            b.push_str(&format!("    {}\n", fs));
                        }
                        b.push_str(&w(" }"));
                    }
                }
                Ty::CNamed(n) => {
                    // A C struct prints as a Uni struct does, with the fields Uni can reach.
                    let fields = g.p.c_records.get(n).cloned().unwrap_or_default();
                    let name = crate::types::c_display(n);
                    if fields.is_empty() {
                        b.push_str(&w(name));
                    } else {
                        b.push_str(&w(&format!("{} {{ ", name)));
                        for (i, (f, ft)) in fields.iter().enumerate() {
                            let sep = if i > 0 { ", " } else { "" };
                            b.push_str(&w(&format!("{}{}: ", sep, f)));
                            let fs = g.fmt_stmt(ft, "o", &format!("x.{}", f), "true");
                            b.push_str(&format!("    {}\n", fs));
                        }
                        b.push_str(&w(" }"));
                    }
                }
                Ty::Enum(id) => {
                    let e = g.p.enums[*id].clone();
                    let plain = e.is_plain();
                    b.push_str(&format!("    switch ({}) {{\n", if plain { "x" } else { "x.tag" }));
                    for v in &e.variants {
                        b.push_str(&format!("    case {}_{}:\n", e.name, v.name));
                        if v.fields.is_empty() {
                            b.push_str(&format!("    {}", w(&v.name)));
                        } else {
                            b.push_str(&format!("    {}", w(&format!("{}(", v.name))));
                            for (i, f) in v.fields.iter().enumerate() {
                                if i > 0 {
                                    b.push_str(&format!("    {}", w(", ")));
                                }
                                let fs = g.fmt_stmt(&f.ty, "o", &format!("x.u.{}.{}", v.name, field_name(&f.name)), "true");
                                b.push_str(&format!("        {}\n", fs));
                            }
                            b.push_str(&format!("    {}", w(")")));
                        }
                        b.push_str("        break;\n");
                    }
                    b.push_str("    default: break;\n    }\n");
                }
                _ => {}
            }
            b
        })
    }

    // ---------- shared handles ----------

    /// `shared T` and `weak T` point at `{strong, [weak], value}`. The counts' layout is written
    /// after every other type, since `T` may itself hold handles to this type.
    fn rc_type(&mut self, t: &Ty) -> String {
        let name = format!("uni_Rc_{}", self.mangle(t));
        if self.defined.insert(name.clone()) {
            self.fwd.push_str(&format!("typedef struct {} {};\n", name, name));
            self.pending_rc.push(t.clone());
        }
        name
    }

    fn has_weak(&self, t: &Ty) -> bool {
        self.weak_types.contains(t)
    }

    fn rc_helper(&mut self, op: &str, inner: &Ty) -> String {
        let rt = self.rc_type(inner);
        let it = self.c_type(inner);
        let name = format!("uni_rc_{}_{}", op, self.mangle(inner));
        let weak = self.has_weak(inner);
        // The change counters of a `shared mut` object come after the value and start at zero.
        let alloc = "uni_alloc(sizeof *p)";
        let zero = "    UNI_RC_ZERO(p);\n";
        if self.atomic_types.contains(inner) {
            // Handles of this type are copied and dropped on worker threads too.
            return match op {
                "new" => self.helper(&name, format!("static inline {} *{}({} v)", rt, name, it), move |_| {
                    format!("    {} *p = {};\n    p->strong = 1;\n{}    p->value = v;\n{}    return p;\n", rt, alloc, if weak { "    p->weak = 1;\n" } else { "" }, zero)
                }),
                "inc" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| "    if (p) __atomic_fetch_add(&p->strong, 1, __ATOMIC_RELAXED);\n    return p;\n".into()),
                "weak" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| "    if (p) __atomic_fetch_add(&p->weak, 1, __ATOMIC_RELAXED);\n    return p;\n".into()),
                "get" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| {
                    "    if (!p) return NULL;\n    int64_t n = __atomic_load_n(&p->strong, __ATOMIC_RELAXED);\n    while (n > 0)\n        if (__atomic_compare_exchange_n(&p->strong, &n, n + 1, true, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) return p;\n    return NULL;\n".into()
                }),
                _ => unreachable!(),
            };
        }
        match op {
            "new" => self.helper(&name, format!("static inline {} *{}({} v)", rt, name, it), move |_| {
                // Strong handles together hold one weak reference, so the value's own drop can never free its box.
                format!("    {} *p = {};\n    p->strong = 1;\n{}    p->value = v;\n{}    return p;\n", rt, alloc, if weak { "    p->weak = 1;\n" } else { "" }, zero)
            }),
            "inc" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| "    if (p) p->strong++;\n    return p;\n".into()),
            "weak" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| "    if (p) p->weak++;\n    return p;\n".into()),
            "get" => self.helper(&name, format!("static inline {} *{}({} *p)", rt, name, rt), |_| "    if (p && p->strong > 0) { p->strong++; return p; }\n    return NULL;\n".into()),
            _ => unreachable!(),
        }
    }

    // ---------- tasks ----------

    /// A call into `runtime_std.h`, with its success and failure wrapped as a `Result` or optional.
    fn std_call(&mut self, f: ir::StdFn, a: &[String], ty: &Ty) -> String {
        use ir::StdFn as F;
        let rt = self.c_type(ty);
        let (v, e, r) = (self.fresh_name("v"), self.fresh_name("e"), self.fresh_name("r"));
        // `call` gets the addresses to write the value and the error message to.
        let result = |value: Option<&str>, copy: bool, call: String| -> String {
            let decl = match value {
                Some(t) => format!("{} {} = {{0}}; ", t, v),
                None => String::new(),
            };
            let ok = match value {
                Some(_) if copy => format!("memcpy(&{}.ok, &{}, sizeof {});", r, v, v),
                Some(_) => format!("{}.ok = {};", r, v),
                None => String::new(),
            };
            format!("({{ {}uni_String {} = {{0}}; {} {} = {{0}}; if ({}) {{ {} }} else {{ {}.is_err = true; {}.err.message = {}; }} {}; }})", decl, e, rt, r, call, ok, r, r, e, r)
        };
        let vr = format!("&{}", v);
        let er = format!("&{}", e);
        match f {
            F::FsReadText => result(Some("uni_String"), false, format!("uni_fs_read({}, true, {}, {})", a[0], vr, er)),
            F::FsReadBytes => result(Some("uni_String"), true, format!("uni_fs_read({}, false, {}, {})", a[0], vr, er)),
            F::FsWriteText | F::FsAppendText => {
                let append = f == F::FsAppendText;
                result(None, false, format!("uni_fs_write({}, {}, {}, {})", a[0], a[1], append, er))
            }
            F::FsWriteBytes => {
                let b = self.fresh_name("b");
                let call = result(None, false, format!("uni_fs_write({}, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, false, {})", a[0], b, b, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[1], b, a[1], call)
            }
            F::FsExists => format!("uni_fs_exists({})", a[0]),
            F::StringFromUtf8Lossy => format!("({{ __typeof__({}) _b = {}; uni_string_from_utf8_lossy((uni_str){{ (const uint8_t *)_b.ptr, _b.len }}); }})", a[0], a[0]),
            F::StringFromUtf8 => {
                let b = self.fresh_name("b");
                let call = result(Some("uni_String"), false, format!("uni_string_from_utf8((uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {}, {})", b, b, vr, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[0], b, a[0], call)
            }
            F::SysRandomU64 => "uni_sys_random_u64()".into(),
            F::SysSecureRandom => {
                let lt = self.c_type(ty);
                format!("({{ uni_String _r = uni_sys_secure_random({}); {} _l; memcpy(&_l, &_r, sizeof _l); _l; }})", a[0], lt)
            }
            F::SysUnixMs => "uni_sys_unix_ms()".into(),
            F::SysProcessRandom => "uni_sys_process_random()".into(),
            F::SysProcessCounter => "uni_sys_process_counter()".into(),
            F::SysOsType => "uni_sys_os_type()".into(),
            F::SysF64Bits => format!("({{ double _d = {}; uint64_t _u; memcpy(&_u, &_d, sizeof _u); _u; }})", a[0]),
            F::SysF64FromBits => format!("({{ uint64_t _u = {}; double _d; memcpy(&_d, &_u, sizeof _d); _d; }})", a[0]),
            F::SysUtcOffset => format!("uni_sys_utc_offset_min({})", a[0]),
            F::SysFileOpen => result(Some("int64_t"), false, format!("uni_sys_file_open({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysFileRead => result(Some("uni_String"), true, format!("uni_sys_file_read({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysFileWrite => result(None, false, format!("uni_sys_file_write({}, {}, {})", a[0], a[1], er)),
            F::SysFileWriteBytes => {
                let b = self.fresh_name("b");
                let call = result(None, false, format!("uni_sys_file_write({}, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {})", a[0], b, b, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[1], b, a[1], call)
            }
            F::SysFileSeek => result(Some("int64_t"), false, format!("uni_sys_file_seek({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysFileSync => result(None, false, format!("uni_sys_file_sync({}, {})", a[0], er)),
            F::SysFileTruncate => result(None, false, format!("uni_sys_file_truncate({}, {}, {})", a[0], a[1], er)),
            F::SysFileLock => result(Some("bool"), false, format!("uni_sys_file_lock({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysFileStat => result(Some("uni_I64s"), true, format!("uni_sys_file_stat({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysFileChmod => result(None, false, format!("uni_sys_file_chmod({}, {}, {})", a[0], a[1], er)),
            F::SysFileSymlink => result(None, false, format!("uni_sys_file_symlink({}, {}, {})", a[0], a[1], er)),
            F::SysFileReadLink => result(Some("uni_String"), false, format!("uni_sys_file_read_link({}, {}, {})", a[0], vr, er)),
            F::SysFileRealPath => result(Some("uni_String"), false, format!("uni_sys_file_real_path({}, {}, {})", a[0], vr, er)),
            F::SysFileClose => result(None, false, format!("uni_sys_file_close({}, {})", a[0], er)),
            F::SysFileCopy => result(Some("int64_t"), false, format!("uni_sys_file_copy({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysFileRemoveAll => result(None, false, format!("uni_sys_file_remove_all({}, {})", a[0], er)),
            F::SysTempMake => result(Some("uni_String"), false, format!("uni_sys_temp_make({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysPid => "uni_sys_pid()".into(),
            F::SysContainPanic => unreachable!("generated by `contain_panic`"),
            F::SysSignalNumber => format!("uni_sys_signal_number({})", a[0]),
            F::SysSignalListen => result(Some("uni_I64s"), true, format!("uni_sys_signal_listen({}, {})", vr, er)),
            F::SysSignalAdd => result(None, false, format!("uni_sys_signal_add({}, {}, {})", a[0], a[1], er)),
            F::SysSignalClose => format!("uni_sys_signal_close({}, {})", a[0], a[1]),
            F::SysSignalPoll => format!("uni_sys_signal_poll({})", a[0]),
            F::SysWatchBackend => "uni_sys_watch_backend()".into(),
            F::SysWatchOpen => result(Some("int64_t"), false, format!("uni_sys_watch_open({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysWatchRead => result(Some("uni_String"), true, format!("uni_sys_watch_read({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysWatchClose => format!("uni_sys_watch_close({})", a[0]),
            F::SysWatchFree => format!("uni_sys_watch_free({})", a[0]),
            F::SysWatchReadAsync => {
                let (st, finish, rdrop) = self.net_task(ty);
                format!(
                    "({{ struct {} *_t = (struct {} *)uni_task_new(sizeof *_t, NULL); _t->op.io.hdr.result = &_t->result; _t->op.io.hdr.drop_result = {}; _t->op.finish = {}; uni_netop_watch(&_t->op, {}, {}); uni_netop_start(&_t->op, true); }})",
                    st, st, rdrop, finish, a[0], a[1]
                )
            }
            F::SysSignalSet => format!("uni_sys_signal_set({}, {})", a[0], a[1]),
            F::SysSignalSend => result(None, false, format!("uni_sys_signal_send({}, {}, {})", a[0], a[1], er)),
            F::SysTcpConnect => result(Some("int64_t"), false, format!("uni_sys_tcp_connect({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysTcpListen => result(Some("int64_t"), false, format!("uni_sys_tcp_listen({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysTcpAccept => result(Some("int64_t"), false, format!("uni_sys_tcp_accept({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysLocalPort => format!("uni_sys_local_port({})", a[0]),
            F::SysRead => result(Some("uni_String"), true, format!("uni_sys_read({}, {}, {}, {}, {}, {})", a[0], a[1], a[2], a[3], vr, er)),
            F::SysWrite => result(None, false, format!("uni_sys_write({}, {}, {}, {}, {})", a[0], a[1], a[2], a[3], er)),
            F::SysWriteBytes => {
                let b = self.fresh_name("b");
                let call = result(None, false, format!("uni_sys_write({}, {}, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {}, {})", a[0], a[1], b, b, a[3], er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[2], b, a[2], call)
            }
            F::SysClose => format!("uni_sys_close({}, {})", a[0], a[1]),
            F::SysShutdownWrite => format!("uni_sys_shutdown_write({}, {})", a[0], a[1]),
            F::SysIdle => format!("uni_sys_idle({})", a[0]),
            F::SysTlsFd => format!("uni_sys_tls_fd({}, {})", a[0], a[1]),
            F::SysShutdown => format!("uni_sys_shutdown({}, {})", a[0], a[1]),
            F::SysStopListening => format!("uni_sys_stop_listening({})", a[0]),
            F::SysTlsConnect => result(Some("int64_t"), false, format!("uni_sys_tls_connect({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysTlsConnectUnverified => result(Some("int64_t"), false, format!("uni_sys_tls_connect_unverified({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysTlsServer => result(Some("int64_t"), false, format!("uni_sys_tls_server({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::SysTlsServerFree => format!("uni_sys_tls_server_free({})", a[0]),
            F::SysTlsServerAlpn => result(None, false, format!("uni_sys_tls_server_alpn({}, {}, {})", a[0], a[1], er)),
            F::SysTlsAlpn => format!("uni_sys_tls_alpn({})", a[0]),
            F::SysTlsAccept => result(Some("int64_t"), false, format!("uni_sys_tls_accept({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysTlsConnectChecked => result(Some("int64_t"), false, format!("uni_sys_tls_connect_checked({}, {}, {}, {}, {}, {}, {}, {})", a[0], a[1], a[2], a[3], a[4], a[5], vr, er)),
            F::SysConnectAsync
            | F::SysAcceptAsync
            | F::SysReadAsync
            | F::SysWriteAsync
            | F::SysWriteBytesAsync
            | F::SysWritePartsAsync
            | F::SysTlsConnectAsync
            | F::SysTlsConnectUnverifiedAsync
            | F::SysTlsAcceptAsync
            | F::SysTlsConnectCheckedAsync => {
                let (st, finish, rdrop) = self.net_task(ty);
                let op = "&_t->op";
                let start = match f {
                    F::SysConnectAsync => format!("uni_netop_connect_async({}, {}, {}, {})", op, a[0], a[1], a[2]),
                    F::SysAcceptAsync => format!("(uni_netop_accept({}, {}, {}), uni_netop_start({}, true))", op, a[0], a[1], op),
                    F::SysReadAsync => format!("(uni_netop_read({}, {}, {}, {}, {}), uni_netop_start({}, true))", op, a[0], a[1], a[2], a[3], op),
                    F::SysWriteAsync => format!("(uni_netop_write({}, {}, {}, {}, {}), uni_netop_start({}, true))", op, a[0], a[1], a[2], a[3], op),
                    F::SysWriteBytesAsync => format!(
                        "(({{ __typeof__({}) _b = {}; uni_netop_write({}, {}, {}, (uni_str){{ (const uint8_t *)_b.ptr, _b.len }}, {}); }}), uni_netop_start({}, true))",
                        a[2], a[2], op, a[0], a[1], a[3], op
                    ),
                    F::SysWritePartsAsync => format!(
                        "(({{ __typeof__({}) _b = {}; uni_netop_write({}, {}, {}, {}, {}); uni_string_push(&({})->data, (uni_str){{ (const uint8_t *)_b.ptr, _b.len }}); }}), uni_netop_start({}, true))",
                        a[3], a[3], op, a[0], a[1], a[2], a[4], op, op
                    ),
                    F::SysTlsConnectAsync => format!("uni_netop_start({}, uni_netop_tls_connect({}, {}, {}, {}))", op, op, a[0], a[1], a[2]),
                    F::SysTlsConnectCheckedAsync => {
                        format!("uni_netop_start({}, uni_netop_tls_connect_checked({}, {}, {}, {}, {}, {}, {}))", op, op, a[0], a[1], a[2], a[3], a[4], a[5])
                    }
                    F::SysTlsConnectUnverifiedAsync => format!("uni_netop_start({}, uni_netop_tls_connect_unverified({}, {}, {}, {}))", op, op, a[0], a[1], a[2]),
                    _ => format!("uni_netop_start({}, uni_netop_tls_accept({}, {}, {}, {}))", op, op, a[0], a[1], a[2]),
                };
                format!(
                    "({{ struct {} *_t = (struct {} *)uni_task_new(sizeof *_t, NULL); _t->op.io.hdr.result = &_t->result; _t->op.io.hdr.drop_result = {}; _t->op.finish = {}; {}; }})",
                    st, st, rdrop, finish, start
                )
            }
            F::SysSqliteOpen => result(Some("int64_t"), false, format!("uni_sys_sqlite_open({}, {}, {})", a[0], vr, er)),
            F::SysSqliteClose => format!("uni_sys_sqlite_close({})", a[0]),
            F::SysSqlitePrepare => result(Some("int64_t"), false, format!("uni_sys_sqlite_prepare({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysSqliteTail => format!("uni_sys_sqlite_tail({})", a[0]),
            F::SysSqliteParamCount => format!("uni_sys_sqlite_param_count({})", a[0]),
            F::SysSqliteBindNull => result(None, false, format!("uni_sys_sqlite_bind({}, {}, 0, 0, 0, (uni_str){{0}}, {})", a[0], a[1], er)),
            F::SysSqliteBindInt => result(None, false, format!("uni_sys_sqlite_bind({}, {}, 1, {}, 0, (uni_str){{0}}, {})", a[0], a[1], a[2], er)),
            F::SysSqliteBindReal => result(None, false, format!("uni_sys_sqlite_bind({}, {}, 2, 0, {}, (uni_str){{0}}, {})", a[0], a[1], a[2], er)),
            F::SysSqliteBindText => result(None, false, format!("uni_sys_sqlite_bind({}, {}, 3, 0, 0, {}, {})", a[0], a[1], a[2], er)),
            F::SysSqliteBindBlob => {
                let b = self.fresh_name("b");
                let call = result(None, false, format!("uni_sys_sqlite_bind({}, {}, 4, 0, 0, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {})", a[0], a[1], b, b, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[2], b, a[2], call)
            }
            F::SysSqliteStep => result(Some("bool"), false, format!("uni_sys_sqlite_step({}, {}, {})", a[0], vr, er)),
            F::SysSqliteColumnCount => format!("uni_sys_sqlite_column_count({})", a[0]),
            F::SysSqliteColumnName => format!("uni_sys_sqlite_column_name({}, {})", a[0], a[1]),
            F::SysSqliteColumnType => format!("uni_sys_sqlite_column_type({}, {})", a[0], a[1]),
            F::SysSqliteColumnInt => format!("uni_sys_sqlite_column_int({}, {})", a[0], a[1]),
            F::SysSqliteColumnReal => format!("uni_sys_sqlite_column_real({}, {})", a[0], a[1]),
            F::SysSqliteColumnText => format!("uni_sys_sqlite_column_text({}, {})", a[0], a[1]),
            F::SysSqliteColumnBlob => {
                let lt = self.c_type(ty);
                format!("({{ uni_String _r = uni_sys_sqlite_column_blob({}, {}); {} _l; memcpy(&_l, &_r, sizeof _l); _l; }})", a[0], a[1], lt)
            }
            F::SysSqliteFinalize => format!("uni_sys_sqlite_finalize({})", a[0]),
            F::SysSqliteChanges => format!("uni_sys_sqlite_changes({})", a[0]),
            F::SysSqliteLastId => format!("uni_sys_sqlite_last_id({})", a[0]),
            F::SysProcSpawn => result(
                Some("uni_I64s"),
                true,
                format!("uni_sys_proc_spawn({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {})", a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], vr, er),
            ),
            F::SysProcWait => result(Some("int64_t"), false, format!("uni_sys_proc_wait({}, {}, {})", a[0], vr, er)),
            F::SysProcTryWait => result(Some("int64_t"), false, format!("uni_sys_proc_try_wait({}, {}, {})", a[0], vr, er)),
            F::SysProcKill => result(None, false, format!("uni_sys_proc_kill({}, {}, {})", a[0], a[1], er)),
            F::SysProcKillGroup => result(None, false, format!("uni_sys_proc_kill_group({}, {}, {})", a[0], a[1], er)),
            F::SysProcGroupAlive => format!("uni_sys_proc_group_alive({})", a[0]),
            F::SysProcWaitAsync => {
                let (st, finish, rdrop) = self.net_task(ty);
                format!(
                    "({{ struct {} *_t = (struct {} *)uni_task_new(sizeof *_t, NULL); _t->op.io.hdr.result = &_t->result; _t->op.io.hdr.drop_result = {}; _t->op.finish = {}; uni_netop_proc_wait(&_t->op, {}); }})",
                    st, st, rdrop, finish, a[0]
                )
            }
            F::SysProcCollect => {
                let b = self.fresh_name("b");
                let call = result(Some("int64_t"), false, format!("uni_sys_proc_collect({}, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {}, {}, {}, {}, {}, {})", a[0], b, b, a[2], a[3], a[4], a[5], vr, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[1], b, a[1], call)
            }
            F::SysProcAbandon => format!("uni_sys_proc_abandon({}, {})", a[0], a[1]),
            F::SysProcForget => format!("uni_sys_proc_forget({})", a[0]),
            F::SysProcTake => {
                let lt = self.c_type(ty);
                format!("({{ uni_String _r = uni_sys_proc_take({}, {}); {} _l; memcpy(&_l, &_r, sizeof _l); _l; }})", a[0], a[1], lt)
            }
            F::SysZlibNew => result(Some("int64_t"), false, format!("uni_sys_zlib_new({}, {}, {}, {}, {})", a[0], a[1], a[2], vr, er)),
            F::SysZlibFeed => {
                let b = self.fresh_name("b");
                let call = result(Some("uni_String"), true, format!("uni_sys_zlib_feed({}, (uni_str){{ (const uint8_t *){}.ptr, {}.len }}, {}, {}, {})", a[0], b, b, a[2], vr, er));
                format!("({{ __typeof__({}) {} = {}; {}; }})", a[1], b, a[1], call)
            }
            F::SysZlibEnd => format!("uni_sys_zlib_end({})", a[0]),
            F::SysZlibLimit => format!("uni_sys_zlib_limit({}, {})", a[0], a[1]),
            F::FsIsDir => format!("uni_fs_is_dir({})", a[0]),
            F::FsListDir => result(Some("uni_Strings"), true, format!("uni_fs_list_dir({}, {}, {})", a[0], vr, er)),
            F::FsCreateDir => result(None, false, format!("uni_fs_create_dir({}, {})", a[0], er)),
            F::FsRemove => result(None, false, format!("uni_fs_remove({}, {})", a[0], er)),
            F::FsRename => result(None, false, format!("uni_fs_rename({}, {}, {})", a[0], a[1], er)),
            F::OsPeakMemory => "uni_os_peak_memory()".into(),
            F::OsCwd => result(Some("uni_String"), false, format!("uni_os_cwd({}, {})", vr, er)),
            F::OsHome => result(Some("uni_String"), false, format!("uni_os_folder(0, {}, {})", vr, er)),
            F::OsCaches => result(Some("uni_String"), false, format!("uni_os_folder(1, {}, {})", vr, er)),
            F::OsDocuments => result(Some("uni_String"), false, format!("uni_os_folder(2, {}, {})", vr, er)),
            F::ProcessRun => result(Some("int64_t"), false, format!("uni_process_run({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::ProcessOutput => result(Some("uni_String"), false, format!("uni_process_output({}, {}, {}, {})", a[0], a[1], vr, er)),
            F::IoReadLine | F::OsEnv => {
                let call = if f == F::IoReadLine { format!("uni_io_read_line({})", vr) } else { format!("uni_os_env({}, {})", a[0], vr) };
                format!("({{ uni_String {} = {{0}}; {} {} = {{0}}; if ({}) {{ {}.has = true; {}.value = {}; }} else uni_string_drop(&{}); {}; }})", v, rt, r, call, r, r, v, v, r)
            }
            F::IoReadAll => "uni_io_read_all()".into(),
            F::IoWrite | F::IoEwrite => {
                let o = if f == F::IoWrite { "&uni_stdout_v" } else { "&uni_stderr_v" };
                format!("uni_write_locked({}, {})", o, a[0])
            }
            F::IoFlush => "uni_flush_stdout()".into(),
            F::OsExit => format!("uni_os_exit({})", a[0]),
            F::TestingSkip => format!("uni_test_skip({})", a[0]),
        }
    }

    /// A function that frees a result of type `t` held behind a `void *`, or `NULL`.
    fn result_drop(&mut self, t: &Ty) -> String {
        if !self.owned(t) {
            return "NULL".into();
        }
        let ct = self.c_type(t);
        let name = format!("uni_dropres_{}", self.mangle(t));
        let d = self.drop_stmt(t, &format!("({} *)p", ct));
        self.helper(&name, format!("static void {}(void *p)", name), move |_| format!("    {}\n", d))
    }

    /// `some` and `none` of `T?` for a value of type `T` at the pointer `e`.
    fn opt_from_ptr(&mut self, t: &Ty) -> (String, String) {
        let it = self.c_type(t);
        let opt = Ty::Option(Box::new(t.clone()));
        let ot = self.c_type(&opt);
        if opt.is_nullable_ptr_option() {
            (format!("*({} *)e", it), "NULL".to_string())
        } else {
            (format!("(({}){{ .has = true, .value = *({} *)e }})", ot, it), format!("(({}){{0}})", ot))
        }
    }

    /// For a `Channel<T>`: the struct of a receive with room for its `T?` (an async receive, or
    /// an arm of a blocking `select`), and the function that gives it its value.
    fn chan_recv_struct(&mut self, t: &Ty) -> (String, String) {
        let m = self.mangle(t);
        let opt = Ty::Option(Box::new(t.clone()));
        let ot = self.c_type(&opt);
        let task = format!("uni_recvtask_{}", m);
        if !self.helpers.contains(&task) {
            self.helpers.insert(task.clone());
            self.defs.push_str(&format!("struct {} {{ uni_recv r; {} result; }};\n", task, ot));
        }
        let deliver = format!("uni_deliver_{}", m);
        let (some, none) = self.opt_from_ptr(t);
        let tk = task.clone();
        self.helper(&deliver, format!("static void {}(uni_recv *w, void *e)", deliver), move |_| {
            format!("    struct {} *r = (struct {} *)w;\n    r->result = e ? {} : {};\n", tk, tk, some, none)
        });
        (task, deliver)
    }

    /// For a `Channel<T>`: the function that starts an async receive, `ch.receive()`, or with
    /// `timed` one with a time limit, `ch.receive_timeout(ms)`.
    fn chan_recv_helpers(&mut self, t: &Ty, timed: bool) -> String {
        let m = self.mangle(t);
        let opt = Ty::Option(Box::new(t.clone()));
        // A value nobody awaited, because the receive was dropped or the task waiting for it
        // cancelled, goes back to the channel instead of being dropped.
        let (has, value) = if opt.is_nullable_ptr_option() { ("r->result{ok} != NULL", "&r->result{ok}") } else { ("r->result{ok}.has", "&r->result{ok}.value") };
        if !timed {
            let (task, deliver) = self.chan_recv_struct(t);
            let rdrop = self.result_drop(&opt);
            let back = format!("uni_recvdrop_{}", m);
            let tk = task.clone();
            let (has, value) = (has.replace("{ok}", ""), value.replace("{ok}", ""));
            let otherwise = if rdrop == "NULL" { String::new() } else { format!("\n    else {}(res);", rdrop) };
            self.helper(&back, format!("static void {}(void *res)", back), move |_| {
                format!(
                    "    struct {} *r = (struct {} *)((char *)res - offsetof(struct {}, result));\n    if (!r->r.hdr.awaited && r->r.hdr.aux && {}) uni_chan_unrecv((uni_chan *)r->r.hdr.aux, {});{}\n    uni_chan_settle(&r->r);\n",
                    tk, tk, tk, has, value, otherwise
                )
            });
            let recv = format!("uni_recv_{}", m);
            return self.helper(&recv, format!("static uni_task *{}(uni_chan *c)", recv), move |_| {
                format!(
                    "    struct {} *r = (struct {} *)uni_task_new(sizeof *r, NULL);\n    r->r.hdr.result = &r->result;\n    r->r.hdr.drop_result = {};\n    r->r.hdr.on_release = uni_chan_recv_release;\n    r->r.deliver = {};\n    return uni_chan_recv(c, &r->r, -1);\n",
                    task, task, back, deliver
                )
            });
        }
        let res = Ty::Result(Box::new(opt.clone()), Box::new(Ty::Error));
        let rct = self.c_type(&res);
        let task = format!("uni_trecvtask_{}", m);
        if !self.helpers.contains(&task) {
            self.helpers.insert(task.clone());
            self.defs.push_str(&format!("struct {} {{ uni_recv r; int64_t ms; {} result; }};\n", task, rct));
        }
        let (some, none) = self.opt_from_ptr(t);
        let deliver = format!("uni_tdeliver_{}", m);
        let tk = task.clone();
        self.helper(&deliver, format!("static void {}(uni_recv *w, void *e)", deliver), move |_| {
            format!("    struct {} *r = (struct {} *)w;\n    r->result.is_err = false;\n    r->result.ok = e ? {} : {};\n", tk, tk, some, none)
        });
        let expire = format!("uni_texpire_{}", m);
        let tk = task.clone();
        self.helper(&expire, format!("static void {}(uni_recv *w)", expire), move |_| {
            format!("    struct {} *r = (struct {} *)w;\n    r->result.is_err = true;\n    r->result.err = uni_chan_timeout_error(r->ms);\n", tk, tk)
        });
        let rdrop = self.result_drop(&res);
        let back = format!("uni_trecvdrop_{}", m);
        let tk = task.clone();
        let (has, value) = (has.replace("{ok}", ".ok"), value.replace("{ok}", ".ok"));
        let otherwise = if rdrop == "NULL" { String::new() } else { format!("\n    else {}(res);", rdrop) };
        self.helper(&back, format!("static void {}(void *res)", back), move |_| {
            format!(
                "    struct {} *r = (struct {} *)((char *)res - offsetof(struct {}, result));\n    if (!r->r.hdr.awaited && r->r.hdr.aux && !r->result.is_err && {}) uni_chan_unrecv((uni_chan *)r->r.hdr.aux, {});{}\n    uni_chan_settle(&r->r);\n",
                tk, tk, tk, has, value, otherwise
            )
        });
        let recv = format!("uni_trecv_{}", m);
        self.helper(&recv, format!("static uni_task *{}(uni_chan *c, int64_t ms)", recv), move |_| {
            format!(
                "    struct {} *r = (struct {} *)uni_task_new(sizeof *r, NULL);\n    r->r.hdr.result = &r->result;\n    r->r.hdr.drop_result = {};\n    r->r.hdr.on_release = uni_chan_recv_release;\n    r->r.deliver = {};\n    r->r.expire = {};\n    r->ms = ms < 0 ? 0 : ms;\n    return uni_chan_recv(c, &r->r, r->ms);\n",
                task, task, back, deliver, expire
            )
        })
    }

    /// A socket operation as a task: its C struct (the operation and room for its `Result`), the
    /// function that makes the `Result`, and the one that drops it.
    fn net_task(&mut self, ty: &Ty) -> (String, String, String) {
        let Ty::Task(rt) = ty else { unreachable!() };
        let rt = (**rt).clone();
        let m = self.mangle(&rt);
        let rct = self.c_type(&rt);
        let st = format!("uni_nettask_{}", m);
        if !self.helpers.contains(&st) {
            self.helpers.insert(st.clone());
            self.defs.push_str(&format!("struct {} {{ uni_netop op; {} result; }};\n", st, rct));
        }
        let ok = match &rt {
            Ty::Result(v, _) if **v == Ty::Void => String::new(),
            Ty::Result(v, _) if matches!(**v, Ty::List(_)) => "memcpy(&t->result.ok, &op->val, sizeof op->val); ".into(),
            _ => "t->result.ok = op->ival; ".into(),
        };
        let finish = format!("uni_netfinish_{}", m);
        let s2 = st.clone();
        self.helper(&finish, format!("static void {}(uni_netop *op)", finish), move |_| {
            format!("    struct {} *t = (struct {} *)op;\n    if (op->ok) {{ t->result.is_err = false; {}}} else {{ t->result.is_err = true; t->result.err.message = op->err; }}\n", s2, s2, ok)
        });
        let rdrop = self.result_drop(&rt);
        (st, finish, rdrop)
    }

    /// `spawn`: a job holding the closure and room for its result.
    fn spawn_helper(&mut self, fty: &Ty, rt: &Ty) -> String {
        let m = self.mangle(rt);
        let name = format!("uni_spawn_{}", m);
        if self.helpers.contains(&name) {
            return name;
        }
        let ft = self.c_type(fty);
        let job = format!("uni_job_{}", m);
        let void = *rt == Ty::Void;
        let rct = self.c_type(rt);
        self.defs.push_str(&format!("struct {} {{ uni_task hdr; {} f; {} }};\n", job, ft, if void { String::new() } else { format!("{} result;", rct) }));
        let fdrop = self.drop_stmt(fty, "&j->f");
        let rdrop = self.result_drop(rt);
        let run = format!("uni_jobrun_{}", m);
        let drop = format!("uni_jobdrop_{}", m);
        let call = if void { "j->f.call(j->f.env);".to_string() } else { "j->result = j->f.call(j->f.env);".to_string() };
        self.helper(&run, format!("static void {}(uni_task *t)", run), move |_| format!("    struct {} *j = (struct {} *)t;\n    {}\n", job, job, call));
        let job = format!("uni_job_{}", m);
        self.helper(&drop, format!("static void {}(uni_task *t)", drop), move |_| format!("    struct {} *j = (struct {} *)t;\n    {}\n", job, job, fdrop));
        let job = format!("uni_job_{}", m);
        let result = if void { String::new() } else { format!("    j->hdr.result = &j->result;\n    j->hdr.drop_result = {};\n", rdrop) };
        self.helper(&name, format!("static uni_task *{}({} f)", name, ft), move |_| {
            format!(
                "    struct {} *j = (struct {} *)uni_task_new(sizeof *j, NULL);\n    j->f = f;\n{}    j->hdr.run_job = {};\n    j->hdr.drop_job = {};\n    uni_job_submit(&j->hdr);\n    return &j->hdr;\n",
                job, job, result, run, drop
            )
        })
    }

    /// A local or temporary as code refers to it: a field of the frame in an async function.
    fn lname(&self, c_name: &str) -> String {
        if self.async_mode {
            format!("F->{}", c_name)
        } else {
            c_name.to_string()
        }
    }

    /// A declaration with an initial value; in an async function, an assignment to a frame field.
    fn decl(&mut self, ct: &str, name: &str, value: &str) -> String {
        if self.async_mode {
            self.frame_field(ct, name);
            format!("F->{} = {};", name, value)
        } else {
            format!("{} {} = {};", ct, name, value)
        }
    }

    fn frame_field(&mut self, ct: &str, name: &str) {
        if !self.frame_fields.iter().any(|(_, n)| n == name) {
            self.frame_fields.push((ct.to_string(), name.to_string()));
        }
    }

    /// `await`: the resume point of the state machine.
    fn await_stmt(&mut self, dest: Option<usize>, task: &ir::Expr) {
        if let K::Builtin(Builtin::SelectFirst, args) = &task.kind {
            return self.select_await(dest, args);
        }
        let tv = self.expr(task);
        let tv = self.lock_scope(task, tv);
        // Other tasks run while this one waits.
        self.note(|r| r.any = true);
        let aw = self.fresh_name("wait");
        self.frame_field("uni_task *", &aw);
        self.line(&format!("F->{} = {};", aw, tv));
        self.resume_points += 1;
        let k = self.resume_points;
        self.line(&format!("t->state = {}; case {}:;", k, k));
        // Cancelled while waiting: give up the awaited task and everything held here. When the
        // awaited task has already finished, its value is taken first, and the task stops at
        // its next `await`.
        let cleanup = self.cleanup(Exit::Return).join(" ");
        self.line(&format!("if (t->cancelled && uni_task_stops(t, F->{})) {{ uni_task_drop(&F->{}); {} t->result_taken = true; return 1; }}", aw, aw, cleanup));
        self.line(&format!("if (!uni_task_await(F->{}, t)) return 0;", aw));
        if let Some(d) = dest {
            let l = self.local(d);
            let ct = self.c_type(&l.ty);
            let line = self.decl(&ct, &l.c_name, &format!("*({} *)uni_task_take(F->{})", ct, aw));
            self.line(&line);
            if self.owned(&l.ty) {
                let n = self.lname(&l.c_name);
                self.scopes.last_mut().unwrap().drops.push((n, l.ty.clone()));
            }
        }
        self.line(&format!("uni_task_drop(&F->{});", aw));
    }

    /// `select` in async code: the resume point of the state machine waits for the first of
    /// the tasks, held in variables, and stores its index in `dest`. Those variables are
    /// dropped by the cleanup when the task is cancelled here.
    fn select_await(&mut self, dest: Option<usize>, args: &[ir::Arg]) {
        self.uses_sync = true;
        self.note(|r| r.any = true);
        let tasks: Vec<String> = args.iter().map(|a| self.borrow(&a.expr)).collect();
        let list = format!("(uni_task *[]){{{}}}", tasks.join(", "));
        let n = tasks.len();
        self.resume_points += 1;
        let k = self.resume_points;
        self.line(&format!("t->state = {}; case {}:;", k, k));
        // Cancelled while waiting: as at an `await`, a task that has already finished gives its
        // arm its value first, and the task stops at its next `await`.
        let cleanup = self.cleanup(Exit::Return).join(" ");
        self.line(&format!("if (t->cancelled && uni_select_stops(t, {}, {})) {{ {} t->result_taken = true; return 1; }}", list, n, cleanup));
        let w = self.fresh_name("won");
        self.line(&format!("int {} = uni_select_await({}, {}, t);", w, list, n));
        self.line(&format!("if ({} < 0) return 0;", w));
        if let Some(d) = dest {
            let l = self.local(d);
            let line = self.decl("int64_t", &l.c_name, &format!("(int64_t){}", w));
            self.line(&line);
        }
    }

    // ---------- closures ----------

    /// The struct holding a closure's captures: pointers when borrowed, values when owned.
    fn env_struct(&mut self, f: &Function) -> String {
        let name = format!("uni_env_{}", f.c_name);
        if self.defined.insert(name.clone()) {
            let mut fields = String::new();
            for &(id, by_ref) in f.closure.as_ref().unwrap() {
                let l = &f.locals[id];
                let ct = self.c_type(&l.ty);
                fields.push_str(&format!("{}{} {}; ", ct, if by_ref { " *" } else { "" }, l.c_name));
            }
            self.defs.push_str(&format!("struct {} {{ {}}};\n", name, fields));
        }
        name
    }

    /// A named function with the calling convention of `fn` values: an environment first, and
    /// every argument by value.
    /// A copy of `v`, of type `t`, as a value of type `ty`: text and slices become owned, and a
    /// handle becomes another handle to the same object.
    fn copy_to(&mut self, t: &Ty, ty: &Ty, v: &str) -> String {
        let (t, v) = (t.clone(), v.to_string());
        match &t {
            Ty::Shared(i, _) => {
                let f = self.rc_helper("inc", &(**i).clone());
                return format!("{}({})", f, v);
            }
            Ty::Mutex(_) => return format!("uni_mutex_inc({})", v),
            Ty::Channel(_) => return format!("uni_chan_inc({})", v),
            Ty::RwLock(_) => return format!("uni_rwlock_inc({})", v),
            Ty::Atomic(_) => return format!("uni_atomic_inc({})", v),
            _ => {}
        }
        // In generic code `x.copy()` keeps the type `T`, even when `T` is a view.
        if *ty == t {
            return self.copy_expr(&t, &v);
        }
        match &t {
            Ty::Str => format!("uni_str_to_string({})", v),
            Ty::Slice(e) => {
                let lt = Ty::List(e.clone());
                let lct = self.c_type(&lt);
                let sct = self.c_type(&t);
                let c = self.copy_expr(e, "s.ptr[i]");
                let name = format!("uni_slice_to_list_{}", self.mangle(e));
                let lct2 = lct.clone();
                self.helper(&name, format!("static {} {}({} s)", lct, name, sct), move |_| {
                    format!(
                        "    {} r = {{0}};\n    if (s.len > 0) {{ r.ptr = uni_alloc(sizeof *r.ptr * (size_t)s.len); r.cap = s.len; }}\n    for (int64_t i = 0; i < s.len; i++) r.ptr[i] = {};\n    r.len = s.len;\n    return r;\n",
                        lct2, c
                    )
                });
                format!("{}({})", name, v)
            }
            _ => self.copy_expr(&t, &v),
        }
    }

    /// `fty` is the value's type: an async function's task keeps copies of what it is given.
    /// The value's type may give a read-only parameter of the function as `mut` or `own`
    /// (SPEC.md section 8): the wrapper then reads the place it is given, or drops the value
    /// it is given once the function returns.
    fn fn_wrapper(&mut self, fid: usize, fty: &Ty) -> String {
        let f = &self.p.fns[fid];
        let Ty::Fn(pts, _, modes) = fty else { unreachable!() };
        let modes = *modes;
        let name = format!("uni_fnval_{}{}", f.c_name, modes.mangle());
        let rt = if f.is_async { "uni_task *".to_string() } else { self.c_type(&f.ret) };
        let mut params = vec!["void *env".to_string()];
        let mut args = vec![];
        let mut drops = String::new();
        for (i, &p) in f.params.iter().enumerate() {
            let l = &f.locals[p];
            let pt = pts.get(i).cloned().unwrap_or_else(|| l.ty.clone());
            let ct = self.c_type(&pt);
            let given = modes.get(i);
            let takes = match l.kind {
                LocalKind::Param(m) => m,
                _ => ParamMode::Read,
            };
            let a = format!("a{}", i);
            if given == ParamMode::Mut {
                params.push(format!("{} *{}", ct, a));
                args.push(if l.by_ref { a } else { format!("(*{})", a) });
                continue;
            }
            params.push(format!("{} {}", ct, a));
            if given == ParamMode::Own && takes != ParamMode::Own && self.owned(&pt) {
                // Given to keep, to a function that only reads it: dropped after the call.
                drops.push_str(&format!("    {}\n", self.drop_stmt(&pt, &format!("&{}", a))));
            }
            args.push(if f.is_async && self.owned(&l.ty) {
                self.copy_to(&pt, &l.ty, &a)
            } else if l.by_ref {
                format!("&{}", a)
            } else {
                a
            });
        }
        let call = format!("{}({})", f.c_name, args.join(", "));
        let body = if f.ret == Ty::Void && !f.is_async {
            format!("    (void)env;\n    {};\n{}", call, drops)
        } else if drops.is_empty() {
            format!("    (void)env;\n    return {};\n", call)
        } else {
            format!("    (void)env;\n    {} r = {};\n{}    return r;\n", rt, call, drops)
        };
        self.helper(&name, format!("static {} {}({})", rt, name, params.join(", ")), move |_| body)
    }

    /// The C function with C's conventions that a function is as an `extern fn` value: the
    /// function itself for an `extern fn`; for an `@export fn` the function C calls by its
    /// symbol; otherwise a small function that calls it. These take every parameter by value
    /// where Uni passes a large one by pointer, and a closure that captures nothing is given
    /// no environment.
    fn c_abi_fn(&mut self, fid: usize) -> String {
        self.need(fid);
        let f = &self.p.fns[fid];
        if f.is_extern {
            return f.c_name.clone();
        }
        let export = f.export.clone();
        self.c_callbacks = true;
        let name = match &export {
            Some(_) => format!("uni_export_{}", f.c_name),
            None => format!("uni_cfn_{}", f.c_name),
        };
        if !self.helpers.insert(name.clone()) {
            return name;
        }
        let c_name = f.c_name.clone();
        let ret = f.ret.clone();
        let closure = f.closure.is_some();
        let params: Vec<(Ty, bool)> = f.params.iter().map(|&p| (f.locals[p].ty.clone(), f.locals[p].by_ref)).collect();
        let rt = self.c_type(&ret);
        let mut decls = vec![];
        let mut args = vec![];
        if closure {
            args.push("NULL".to_string());
        }
        for (i, (t, by_ref)) in params.iter().enumerate() {
            let ct = self.c_type(t);
            decls.push(format!("{} a{}", ct, i));
            args.push(if *by_ref { format!("&a{}", i) } else { format!("a{}", i) });
        }
        let decls = if decls.is_empty() { "void".to_string() } else { decls.join(", ") };
        let call = format!("{}({})", c_name, args.join(", "));
        // A panic below C's frames ends the program even in a request (`uni_contain`).
        let body = if matches!(ret, Ty::Void | Ty::Never) {
            format!("    uni_no_contain++;\n    {};\n    uni_no_contain--;\n", call)
        } else {
            format!("    uni_no_contain++;\n    {} r = {};\n    uni_no_contain--;\n    return r;\n", rt, call)
        };
        match export {
            Some(symbol) => {
                // Its own C name, bound to the symbol, so that a header declaring the symbol
                // with C's spelling of the types never clashes with it.
                self.protos.push_str(&format!("{} {}({}) __asm__(UNI_SYM(\"{}\"));\n", rt, name, decls, symbol));
                self.helpers_out.push_str(&format!("{} {}({}) {{\n{}}}\n\n", rt, name, decls, body));
            }
            None => {
                let proto = format!("static {} {}({})", rt, name, decls);
                self.protos.push_str(&format!("{};\n", proto));
                self.helpers_out.push_str(&format!("{} {{\n{}}}\n\n", proto, body));
            }
        }
        name
    }

    /// A C function of the type `spelling` (`R (*)(A, B)`, as a header writes it) that calls
    /// function `fid`, converting each argument to the type Uni gives it: the same value, with
    /// the header's `const`s and `char`s. `None` when the spelling does not fit the function.
    fn c_abi_fn_as(&mut self, fid: usize, spelling: &str) -> Option<String> {
        let Some(Ok((ret_c, params_c))) = crate::cimport::fn_ptr_parts(spelling) else { return None };
        let f = &self.p.fns[fid];
        if f.is_extern || params_c.len() != f.params.len() || params_c.iter().any(|p| p == "...") {
            return None;
        }
        let name = format!("uni_cfn_{}_{:x}", f.c_name, fnv(spelling) & 0xffff_ffff);
        if self.helpers.contains(&name) {
            return Some(name);
        }
        self.need(fid);
        let f = &self.p.fns[fid];
        let c_name = f.c_name.clone();
        let ret = f.ret.clone();
        let closure = f.closure.is_some();
        let params: Vec<(Ty, bool)> = f.params.iter().map(|&p| (f.locals[p].ty.clone(), f.locals[p].by_ref)).collect();
        // A number or pointer converts with a cast; a struct is the header's own type already.
        let scalar = |t: &Ty| matches!(t, Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Ptr(_) | Ty::CFn(..));
        let mut decls = vec![];
        let mut args = vec![];
        if closure {
            args.push("NULL".to_string());
        }
        for (i, ((t, by_ref), pc)) in params.iter().zip(&params_c).enumerate() {
            decls.push(format!("{} a{}", pc, i));
            let ct = self.c_type(t);
            args.push(if *by_ref {
                format!("&a{}", i)
            } else if scalar(t) {
                format!("({})a{}", ct, i)
            } else {
                format!("a{}", i)
            });
        }
        let decls = if decls.is_empty() { "void".to_string() } else { decls.join(", ") };
        let call = format!("{}({})", c_name, args.join(", "));
        let body = if matches!(ret, Ty::Void | Ty::Never) {
            format!("    uni_no_contain++;\n    {};\n    uni_no_contain--;\n", call)
        } else {
            let rt = self.c_type(&ret);
            let back = if scalar(&ret) { format!("({})r", ret_c) } else { "r".to_string() };
            format!("    uni_no_contain++;\n    {} r = {};\n    uni_no_contain--;\n    return {};\n", rt, call, back)
        };
        self.helpers.insert(name.clone());
        let proto = format!("static {} {}({})", ret_c, name, decls);
        self.protos.push_str(&format!("{};\n", proto));
        self.helpers_out.push_str(&format!("{} {{\n{}}}\n\n", proto, body));
        Some(name)
    }

    fn closure_value(&mut self, c: &ir::ClosureLit, ty: &Ty) -> String {
        let f = &self.p.fns[c.fid];
        let ft = self.c_type(ty);
        let caps = f.closure.clone().unwrap_or_default();
        // In a reloadable build a closure value points at a stub that calls the closure's
        // code through the function table, so a closure made before a reload runs the code
        // loaded since.
        let call = if self.opts.dev { format!("{}_stub", f.c_name) } else { f.c_name.clone() };
        if caps.is_empty() {
            return format!("(({}){{ .call = {}, .env = NULL, .drop = NULL }})", ft, call);
        }
        let env = self.env_struct(f);
        if !c.owned {
            // Borrowed: the captures stay where they are; the closure gets their addresses.
            let mut ptrs = vec![];
            for x in &c.captures {
                let lv = self.lvalue(x);
                ptrs.push(format!("&{}", lv));
            }
            // The environment lives as long as the statement, like the other temporaries.
            let e = self.fresh_name("env");
            let e = if self.async_mode {
                self.frame_field(&format!("struct {}", env), &e);
                format!("F->{}", e)
            } else {
                self.temps.last_mut().expect("closures appear inside statements").push((format!("struct {} {}", env, e), Ty::Poison, false));
                e
            };
            return format!("({{ {} = (struct {}){{ {} }}; ({}){{ .call = {}, .env = &{}, .drop = NULL }}; }})", e, env, ptrs.join(", "), ft, call, e);
        }
        // Owned: the captures move into one allocation, freed with the closure.
        let drop_name = format!("uni_envdrop_{}", f.c_name);
        let mut drops = String::new();
        for &(id, _) in &caps {
            let l = &f.locals[id];
            let (t, n) = (l.ty.clone(), l.c_name.clone());
            drops.push_str(&self.drop_stmt(&t, &format!("&e->{}", n)));
        }
        self.helper(&drop_name, format!("static void {}(void *p)", drop_name), move |_| format!("    struct {} *e = p;\n    {}\n    free(e);\n", env, drops));
        let e = self.fresh_name("e");
        let mut code = format!("struct uni_env_{} *{} = uni_alloc(sizeof *{}); ", f.c_name, e, e);
        for (x, &(id, _)) in c.captures.iter().zip(&caps) {
            let v = self.expr(x);
            code.push_str(&format!("{}->{} = {}; ", e, f.locals[id].c_name, v));
        }
        format!("({{ {}({}){{ .call = {}, .env = {}, .drop = {} }}; }})", code, ft, call, e, drop_name)
    }

    fn call_value(&mut self, f: &ir::Expr, args: &[ir::Expr], ret: &Ty, span: Span) -> String {
        if let Ty::CFn(..) = f.ty {
            // A C function pointer is called as C calls it, the pointer worked out first.
            self.note(|r| r.any = true);
            let mut items: Vec<(&ir::Expr, Pass)> = vec![(f, Pass::Value)];
            items.extend(args.iter().map(|a| (a, Pass::Borrow)));
            let (pre, vals) = self.operands(&items);
            return wrap(pre, format!("({})({})", vals[0], vals[1..].join(", ")));
        }
        let ft = self.c_type(&f.ty);
        let fv = self.borrow(f);
        let modes = match &f.ty {
            Ty::Fn(_, _, m) => *m,
            _ => crate::types::Modes::READ,
        };
        // A `void` argument, which a generic `fn(T)` with `T` as `void` was given, is no
        // argument: it is worked out for what it does, first.
        let mut voids = String::new();
        for a in args.iter().filter(|a| a.ty == Ty::Void) {
            let v = self.expr(a);
            voids.push_str(&format!("{}; ", v));
        }
        let args: Vec<&ir::Expr> = args.iter().filter(|a| a.ty != Ty::Void).collect();
        // The views it is given are held while it runs, as in a direct call; a `mut` argument
        // is passed by address and an `own` one moved, as to a named function.
        let given: Vec<(&ir::Expr, ParamMode)> = args.iter().enumerate().map(|(i, a)| (*a, modes.get(i))).collect();
        let (before, mut after, region) = self.call_guards(&given, span);
        self.note(|r| r.any = true);
        let items: Vec<(&ir::Expr, Pass)> = given
            .iter()
            .map(|(a, m)| {
                let pass = match m {
                    ParamMode::Mut => Pass::Change,
                    ParamMode::Own => Pass::Value,
                    ParamMode::Read => Pass::Borrow,
                };
                (*a, pass)
            })
            .collect();
        let (pre, mut vals) = self.operands(&items);
        let pre = format!("{}{}", voids, pre);
        after.push_str(&self.late_holds(&given, &mut vals, region));
        if let Some(r) = region {
            self.close_region(r);
        }
        let h = self.fresh_name("f");
        let mut all = vec![format!("{}.env", h)];
        all.extend(vals);
        let call = format!("{}.call({})", h, all.join(", "));
        if after.is_empty() {
            return format!("({{ {} {} = {}; {}{}; }})", ft, h, fv, pre, call);
        }
        if matches!(ret, Ty::Void | Ty::Never) {
            return format!("({{ {} {} = {}; {}{}{}; {}}})", ft, h, fv, before, pre, call, after);
        }
        let (rt, r) = (self.c_type(ret), self.fresh_name("cr"));
        format!("({{ {} {} = {}; {}{}{} {} = {}; {}{}; }})", ft, h, fv, before, pre, rt, r, call, after, r)
    }

    // ---------- iterator chains ----------

    /// An iterator chain as one loop: each element goes through the steps in turn, and the
    /// closures are written out in place. The chain is a region of its own, like a loop.
    fn iter_loop(&mut self, l: &ir::IterLoop, ty: &Ty) -> String {
        let r = self.open_region();
        self.view_regions.push(r);
        let code = self.iter_loop_inner(l, ty, r);
        self.view_regions.pop();
        self.close_region(r);
        code
    }

    fn iter_loop_inner(&mut self, l: &ir::IterLoop, ty: &Ty, region: usize) -> String {
        let sink = l.sink.expect("unfinished chains are rejected by the checker");
        // Lists, arrays and slices index their elements; other sources have their own loops.
        let (mut code, head, fetch, first, elem) = if let ir::IterSource::Seq = l.source {
            let st = self.c_type(&l.seq.ty);
            let s = self.fresh_name("seq");
            let sv = self.borrow(&l.seq);
            let (len, ptr) = match &l.seq.ty {
                Ty::Array(_, n) => (n.to_string(), format!("{}.a", s)),
                _ => (format!("{}.len", s), format!("{}.ptr", s)),
            };
            let elem = match &l.seq.ty {
                Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => (**e).clone(),
                _ => Ty::Poison,
            };
            (format!("{} {} = {}; ", st, s, sv), None, String::new(), (len, ptr), elem)
        } else {
            let sl = self.source_loop(&l.source, &l.seq, false);
            let mut code = String::new();
            for x in &sl.setup {
                code.push_str(x);
                code.push(' ');
            }
            (code, Some(sl.head), sl.fetch, (String::new(), sl.elem), sl.elem_ty)
        };
        let (len, ptr) = first;
        let rt = self.c_type(ty);
        // What a sink keeps from one element to the next is a temporary of the statement: a `?` or a
        // panic in a later step drops it.
        let keeps = match sink {
            ir::SinkKind::ToList => true,
            ir::SinkKind::First | ir::SinkKind::Last => !l.gives_view() && self.owned(ty),
            _ => false,
        };
        let acc = if keeps { self.add_temp(ty, true) } else { self.fresh_name("acc") };
        match sink {
            _ if keeps => {}
            ir::SinkKind::ToList => unreachable!(),
            ir::SinkKind::First | ir::SinkKind::Last => {
                let none = if ty.is_nullable_ptr_option() { "NULL" } else { "{0}" };
                code.push_str(&format!("{} {} = {}; ", rt, acc, none));
            }
            ir::SinkKind::Position => code.push_str(&format!("{} {} = {{0}}; int64_t {}_at = 0; ", rt, acc, acc)),
            ir::SinkKind::Sum => code.push_str(&format!("{} {} = 0; ", rt, acc)),
            ir::SinkKind::Count => code.push_str(&format!("int64_t {} = 0; ", acc)),
            ir::SinkKind::Any => code.push_str(&format!("bool {} = false; ", acc)),
            ir::SinkKind::All => code.push_str(&format!("bool {} = true; ", acc)),
        }
        let stop = self.fresh_name("stop");
        let counters: Vec<String> = l.stages.iter().map(|_| self.fresh_name("n")).collect();
        for (st, n) in l.stages.iter().zip(&counters) {
            if st.kind == ir::StageKind::Enumerate {
                code.push_str(&format!("int64_t {} = 0; ", n));
            } else if st.kind.counts() {
                let v = self.expr(st.body.as_ref().unwrap());
                code.push_str(&format!("int64_t {} = {}; ", n, v));
            }
        }
        // A `take` that has had all its values ends the loop before the next one is worked out.
        let ends: String = l.stages.iter().zip(&counters).filter(|(st, _)| st.kind == ir::StageKind::Take).map(|(_, n)| format!("if ({} <= 0) break; ", n)).collect();
        // Debug builds: a chain over part of a `shared mut` object checks, before each
        // element, that the steps so far left it alone.
        let mut going = String::new();
        // The places an element depends on, with the object of each kept in a variable.
        let mut element: Vec<Origin> = vec![];
        if let Some(o) = self.shared_origin(&l.seq) {
            let links = Self::links(&o);
            for (k, o) in links.iter().enumerate() {
                if o.dynamic {
                    let (decls, check) = self.dynamic_check(o, l.seq.span, false);
                    for (ct, n, v) in decls {
                        code.push_str(&format!("{} {} = {}; ", ct, n, v));
                    }
                    going.push_str(&check);
                    element.push(o.clone());
                    continue;
                }
                let f = self.shared_check_fn(o, k + 1 == links.len());
                let (object, seen) = (self.fresh_name("gb"), self.fresh_name("gs"));
                let mut at = o.clone();
                at.object = object.clone();
                let lent = self.lent_check(&at, l.seq.span);
                code.push_str(&format!("void *{} = (void *)({}); {}uint32_t {} = {}({}); ", object, o.object, lent, seen, f, object));
                let check = format!("uni_view_check({}({}), {}, {})", f, object, seen, self.loc(l.seq.span));
                going.push_str(&format!("{}; ", self.optional(Site::Check { region, func: f }, check)));
                let mut link = o.clone();
                link.object = object;
                if k + 1 == links.len() && !link.deep {
                    link.deep = true;
                }
                element.push(link);
            }
        }
        let mut guarded: Vec<usize> = vec![];
        let mut mapped = false;
        let mut elem_guard: Option<(String, Option<Origin>)> = None;
        let first_value = match head {
            None => {
                let i = self.fresh_name("i");
                code.push_str(&format!("bool {} = false; for (int64_t {} = 0; {} < {}; {}++) {{ {}{}", stop, i, i, len, i, ends, going));
                format!("{}[{}]", ptr, i)
            }
            Some(h) => {
                code.push_str(&format!("bool {} = false; {} {{ {}{}{} ", stop, h, ends, going, fetch));
                ptr
            }
        };
        // Temporaries of the steps belong to one iteration.
        self.temps.push(vec![]);
        let et = self.c_type(&elem);
        let v0 = self.fresh_name("v");
        let mut body = format!("{} {} = {}; do {{ ", et, v0, first_value);
        let mut cur = v0;
        let mut cur_ty = elem;
        let mut cur_fresh = false;
        for (stage, n) in l.stages.iter().zip(&counters) {
            if let Some(p) = stage.param {
                let pl = self.local(p);
                let pt = self.c_type(&pl.ty);
                let d = self.decl(&pt, &pl.c_name, &cur);
                body.push_str(&d);
                body.push(' ');
                if !mapped {
                    self.guard_element(p, &element, region, &mut guarded, &mut elem_guard, &mut body);
                }
            }
            if stage.kind == ir::StageKind::Map {
                mapped = true;
            }
            match stage.kind {
                ir::StageKind::Map => {
                    let b = stage.body.as_ref().unwrap();
                    let v = self.expr(b);
                    let owned = self.owned(&stage.ty);
                    let out = self.add_temp(&stage.ty, owned);
                    body.push_str(&format!("{} = {}; ", out, v));
                    cur = out;
                    cur_fresh = owned;
                }
                ir::StageKind::Filter => {
                    let v = self.expr(stage.body.as_ref().unwrap());
                    body.push_str(&format!("if (!({})) break; ", v));
                }
                ir::StageKind::Enumerate => {
                    let tt = self.c_type(&stage.ty);
                    let out = self.fresh_name("v");
                    body.push_str(&format!("{} {} = {{ {}++, {} }}; ", tt, out, n, cur));
                    cur = out;
                    cur_fresh = false;
                }
                ir::StageKind::Take => body.push_str(&format!("{}--; ", n)),
                ir::StageKind::Skip => body.push_str(&format!("if ({} > 0) {{ {}--; break; }} ", n, n)),
            }
            cur_ty = stage.ty.clone();
        }
        if let Some(p) = l.param {
            let pl = self.local(p);
            let pt = self.c_type(&pl.ty);
            let d = self.decl(&pt, &pl.c_name, &cur);
            body.push_str(&d);
            body.push(' ');
            if !mapped {
                self.guard_element(p, &element, region, &mut guarded, &mut elem_guard, &mut body);
            }
        }
        match sink {
            ir::SinkKind::ToList => {
                let push = self.list_helper(ty, "push");
                body.push_str(&format!("{}(&{}, {}); ", push, acc, cur));
                if cur_fresh {
                    let ct = self.c_type(&cur_ty);
                    body.push_str(&format!("{} = ({}){{0}}; ", cur, ct));
                }
            }
            ir::SinkKind::Sum => {
                let add = self.arith(BinOp::Add, &cur_ty, &acc, &cur, l.seq.span);
                body.push_str(&format!("{} = {}; ", acc, add));
            }
            ir::SinkKind::Count => body.push_str(&format!("{}++; ", acc)),
            ir::SinkKind::First | ir::SinkKind::Last => {
                if keeps && sink == ir::SinkKind::Last {
                    body.push_str(&self.drop_stmt(ty, &format!("&{}", acc)));
                    body.push(' ');
                }
                if ty.is_nullable_ptr_option() {
                    body.push_str(&format!("{} = {}; ", acc, cur));
                } else {
                    body.push_str(&format!("{}.has = true; {}.value = {}; ", acc, acc, cur));
                }
                if keeps {
                    let ct = self.c_type(&cur_ty);
                    body.push_str(&format!("{} = ({}){{0}}; ", cur, ct));
                }
                if sink == ir::SinkKind::First {
                    body.push_str(&format!("{} = true; ", stop));
                }
            }
            ir::SinkKind::Position => {
                let v = self.expr(l.body.as_ref().unwrap());
                body.push_str(&format!("if ({}) {{ {}.has = true; {}.value = {}_at; {} = true; }} {}_at++; ", v, acc, acc, acc, stop, acc));
            }
            ir::SinkKind::Any => {
                let v = self.expr(l.body.as_ref().unwrap());
                body.push_str(&format!("if ({}) {{ {} = true; {} = true; }} ", v, acc, stop));
            }
            ir::SinkKind::All => {
                let v = self.expr(l.body.as_ref().unwrap());
                body.push_str(&format!("if (!({})) {{ {} = false; {} = true; }} ", v, acc, stop));
            }
        }
        body.push_str("} while (0); ");
        for p in guarded {
            self.origins.remove(&p);
        }
        let temps = self.temps.pop().unwrap();
        let mut decls = String::new();
        let mut drops = String::new();
        for (n, t, d) in &temps {
            let decl = self.temp_decl(n, t);
            decls.push_str(&decl);
            decls.push(' ');
            if *d {
                drops.push_str(&self.drop_stmt(t, &format!("&{}", n)));
                drops.push(' ');
            }
        }
        // A mutex the steps lock is held for one element, not for the rest of the statement,
        // so that the next element can lock it again.
        let locks = l.stages.iter().filter(|s| !s.kind.counts()).filter_map(|s| s.body.as_ref()).chain(l.body.as_ref()).any(expr_locks);
        if locks {
            let mk = self.fresh_name("mk");
            decls = format!("int {} = uni_lock_mark(); {}", mk, decls);
            drops.push_str(&format!("uni_unlock_to({}); ", mk));
        }
        code.push_str(&format!("{{ {}{}{} }} if ({}) break; }} ", decls, body, drops, stop));
        if keeps {
            let r = self.fresh_name("r");
            code.push_str(&format!("{} {} = {}; {} = ({}){{0}}; {}; ", rt, r, acc, acc, rt, r));
        } else {
            code.push_str(&format!("{}; ", acc));
        }
        format!("({{ {}}})", code)
    }

    /// The state, loop header and per-step code of a loop over text, a map or a set. In the
    /// head of a `for` (`head`) a mutex is released once what it goes through has its value;
    /// an iterator chain may go through the locked value itself, so its statement holds it.
    fn source_loop(&mut self, source: &ir::IterSource, seq: &ir::Expr, head: bool) -> SourceLoop {
        let mut setup = vec![];
        let pos0 = self.fresh_name("pos");
        let is_coll = matches!(source, ir::IterSource::MapKeys | ir::IterSource::MapValues | ir::IterSource::MapEntries | ir::IterSource::SetItems);
        let st = self.c_type(&seq.ty);
        let s0 = self.fresh_name("seq");
        let s = if is_coll {
            // A pointer, so the loop sees the collection as it is.
            let v = format!("&{}", self.lvalue(seq));
            let v = if head { self.lock_scope(seq, v) } else { v };
            setup.push(self.decl(&format!("{} *", st), &s0, &v));
            format!("(*{})", self.lname(&s0))
        } else {
            let v = self.borrow(seq);
            let v = if head { self.lock_scope(seq, v) } else { v };
            setup.push(self.decl(&st, &s0, &v));
            self.lname(&s0)
        };
        setup.push(self.decl("int64_t", &pos0, "0"));
        let p = self.lname(&pos0);
        let mut second = None;
        let (head, fetch, elem, elem_ty) = match source {
            ir::IterSource::Seq => unreachable!("lists are indexed directly"),
            ir::IterSource::Split(sep) => {
                let sv = self.borrow(sep);
                let sv = if head { self.lock_scope(sep, sv) } else { sv };
                let (q0, n0) = (self.fresh_name("sep"), self.fresh_name("next"));
                setup.push(self.decl("uni_str", &q0, &sv));
                setup.push(self.decl("int64_t", &n0, "0"));
                let (q, n) = (self.lname(&q0), self.lname(&n0));
                setup.push(format!("if ({}.len == 0) uni_trap({}, \"`split` needs a separator that is not empty\");", q, self.loc(sep.span)));
                (
                    format!("for ({p} = 0; {p} <= {s}.len; {p} = {n} + {q}.len)"),
                    format!("{{ int64_t _f = uni_str_find((uni_str){{ UNI_PADD({s}.ptr, {p}), {s}.len - {p} }}, {q}); {n} = _f < 0 ? {s}.len : {p} + _f; }}"),
                    format!("((uni_str){{ UNI_PADD({s}.ptr, {p}), {n} - {p} }})"),
                    Ty::Str,
                )
            }
            ir::IterSource::Lines => {
                let n0 = self.fresh_name("next");
                setup.push(self.decl("int64_t", &n0, "0"));
                let n = self.lname(&n0);
                (
                    format!("for ({p} = 0; {p} < {s}.len; {p} = {n} + 1)"),
                    format!("{{ const uint8_t *_q = memchr({s}.ptr + {p}, '\\n', (size_t)({s}.len - {p})); {n} = _q ? (int64_t)(_q - {s}.ptr) : {s}.len; }}"),
                    format!("((uni_str){{ {s}.ptr + {p}, {n} - {p} - ({n} > {p} && {s}.ptr[{n} - 1] == '\\r') }})"),
                    Ty::Str,
                )
            }
            ir::IterSource::Chars => {
                let (w0, c0) = (self.fresh_name("w"), self.fresh_name("ch"));
                setup.push(self.decl("int64_t", &w0, "0"));
                setup.push(self.decl("uint32_t", &c0, "0"));
                let (w, c) = (self.lname(&w0), self.lname(&c0));
                (format!("for ({p} = 0; {p} < {s}.len; {p} += {w})"), format!("{c} = uni_utf8_decode({s}.ptr + {p}, {s}.len - {p}, &{w});"), c, Ty::Char)
            }
            ir::IterSource::Bytes => (format!("for ({p} = 0; {p} < {s}.len; {p}++)"), String::new(), format!("{s}.ptr[{p}]"), Ty::Int(IntKind::U8)),
            _ => {
                let (k, v) = map_parts(&seq.ty);
                let head = format!("for ({p} = {s}.c.first; {p} < {s}.c.used; {p}++)");
                let fetch = format!("if (!{s}.c.hashes[{p}]) continue;");
                match source {
                    ir::IterSource::MapValues => (head, fetch, format!("{s}.vals[{p}]"), v.unwrap()),
                    ir::IterSource::MapEntries => {
                        let tt = Ty::Tuple(vec![k, v.unwrap()]);
                        let ct = self.c_type(&tt);
                        (head, fetch, format!("(({ct}){{ {s}.keys[{p}], {s}.vals[{p}] }})"), tt)
                    }
                    _ => {
                        if v.is_some() {
                            second = Some(format!("{s}.vals[{p}]"));
                        }
                        (head, fetch, format!("{s}.keys[{p}]"), k)
                    }
                }
            }
        };
        SourceLoop { setup, head, fetch, elem, elem_ty, second }
    }

    // ---------- maps and sets ----------

    /// The form a key is looked up by: `str` for `String` keys, the key type otherwise.
    fn lookup_ty(k: &Ty) -> Ty {
        if *k == Ty::String {
            Ty::Str
        } else {
            k.clone()
        }
    }

    fn hash_expr(&mut self, t: &Ty, v: &str) -> String {
        match t {
            // Numbers and characters by the keyed hash, which no one can find collisions of;
            // a type of a few values cannot be flooded, and is only mixed.
            Ty::Int(_) | Ty::Char => format!("uni_hash_int((uint64_t)({}))", v),
            Ty::Bool => format!("uni_hash_mix((uint64_t)({}))", v),
            Ty::Ptr(_) | Ty::CFn(..) => format!("uni_hash_int((uint64_t)(uintptr_t)({}))", v),
            Ty::Enum(id) if self.is_plain_enum(*id) => format!("uni_hash_mix((uint64_t)({}))", v),
            Ty::Str => format!("uni_hash_str({})", v),
            Ty::String => format!("uni_hash_str(uni_as_str({}))", v),
            Ty::Void => "0".into(),
            _ => {
                let f = self.hash_fn(t);
                format!("{}({})", f, v)
            }
        }
    }

    fn hash_fn(&mut self, t: &Ty) -> String {
        let name = format!("uni_hash_{}", self.mangle(t));
        let ct = self.c_type(t);
        let proto = format!("static uint64_t {}({} x)", name, ct);
        let t = t.clone();
        self.helper(&name, proto, move |g| match &t {
            Ty::Error => "    return uni_hash_str(uni_as_str(x.message));\n".to_string(),
            Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => {
                let (ptr, len) = if let Ty::Array(_, n) = &t { ("x.a".to_string(), n.to_string()) } else { ("x.ptr".to_string(), "x.len".to_string()) };
                let h = g.hash_expr(e, &format!("{}[i]", ptr));
                format!("    uint64_t h = uni_hash_mix((uint64_t){});\n    for (int64_t i = 0; i < {}; i++) h = uni_hash_combine(h, {});\n    return h;\n", len, len, h)
            }
            Ty::Option(e) => {
                let h = g.hash_expr(e, "x.value");
                format!("    return x.has ? uni_hash_combine(1, {}) : 0;\n", h)
            }
            Ty::Result(v, e) => {
                let he = g.hash_expr(e, "x.err");
                let hv = if **v == Ty::Void { "0".to_string() } else { g.hash_expr(v, "x.ok") };
                format!("    return x.is_err ? uni_hash_combine(2, {}) : uni_hash_combine(3, {});\n", he, hv)
            }
            Ty::Tuple(ts) => {
                let mut b = String::from("    uint64_t h = 0;\n");
                for (i, t) in ts.iter().enumerate() {
                    let x = g.hash_expr(t, &format!("x.f{}", i));
                    b.push_str(&format!("    h = uni_hash_combine(h, {});\n", x));
                }
                b.push_str("    return h;\n");
                b
            }
            Ty::Struct(id) => {
                let fields = g.p.structs[*id].fields.clone();
                let mut b = String::from("    uint64_t h = 0;\n");
                for f in &fields {
                    let x = g.hash_expr(&f.ty, &format!("x.{}", field_name(&f.name)));
                    b.push_str(&format!("    h = uni_hash_combine(h, {});\n", x));
                }
                b.push_str("    return h;\n");
                b
            }
            Ty::Enum(id) => {
                let e = g.p.enums[*id].clone();
                let mut b = String::from("    uint64_t h = uni_hash_mix((uint64_t)x.tag);\n    switch (x.tag) {\n");
                for v in &e.variants {
                    let mut parts = String::new();
                    for f in &v.fields {
                        let x = g.hash_expr(&f.ty, &format!("x.u.{}.{}", v.name, field_name(&f.name)));
                        parts.push_str(&format!("h = uni_hash_combine(h, {}); ", x));
                    }
                    if !parts.is_empty() {
                        b.push_str(&format!("    case {}_{}: {}break;\n", e.name, v.name, parts));
                    }
                }
                b.push_str("    default: break;\n    }\n    return h;\n");
                b
            }
            _ => "    (void)x;\n    return 0;\n".to_string(),
        })
    }

    fn map_helper(&mut self, mt: &Ty, op: &str) -> String {
        let (k, v) = map_parts(mt);
        let lk = Self::lookup_ty(&k);
        let ct = self.c_type(mt);
        let kt = self.c_type(&k);
        let lkt = self.c_type(&lk);
        let name = format!("uni_{}_{}", self.mangle(mt), op);
        if self.helpers.contains(&name) {
            return name;
        }
        let hk = self.hash_expr(&lk, "k");
        let stored = if k == Ty::String { "uni_as_str(m->keys[e - 1])".to_string() } else { "m->keys[e - 1]".to_string() };
        let eq = self.eq_expr(&lk, &stored, "k");
        let own_key = if k == Ty::String { "uni_str_to_string(k)".to_string() } else { self.copy_expr(&k, "k") };
        let vs = if v.is_some() { "sizeof *m->vals" } else { "0" };
        let vt = v.as_ref().map(|v| self.c_type(v)).unwrap_or_default();
        let find = format!("uni_{}_find", self.mangle(mt));
        if op != "find" {
            self.map_helper(mt, "find");
        }
        match op {
            "find" => self.helper(&name, format!("static int64_t {}(const {} *m, {} k, uint64_t h)", name, ct, lkt), move |_| {
                format!(
                    "    if (!m->c.index) return -1;\n    for (uint64_t s = h & (uint64_t)m->c.mask;; s = (s + 1) & (uint64_t)m->c.mask) {{\n        int64_t e = m->c.index[s];\n        if (e == 0) return -1;\n        if (e > 0 && m->c.hashes[e - 1] == h && {}) return e - 1;\n    }}\n",
                    eq
                )
            }),
            "get" => {
                let v = v.unwrap();
                let ot = Ty::Option(Box::new(v.clone()));
                let oc = self.c_type(&ot);
                let ptr = ot.is_nullable_ptr_option();
                self.helper(&name, format!("static {} {}(const {} *m, {} k)", oc, name, ct, lkt), move |_| {
                    let found = if ptr { "    return e < 0 ? NULL : m->vals[e];\n".to_string() } else { format!("    {} r = {{0}};\n    if (e >= 0) {{ r.has = true; r.value = m->vals[e]; }}\n    return r;\n", oc) };
                    format!("    int64_t e = {}(m, k, uni_hash_final({}));\n{}", find, hk, found)
                })
            }
            "contains" => self.helper(&name, format!("static bool {}(const {} *m, {} k)", name, ct, lkt), move |_| format!("    return {}(m, k, uni_hash_final({})) >= 0;\n", find, hk)),
            "at" => self.helper(&name, format!("static {} *{}({} *m, {} k, int line, int col)", vt, name, ct, lkt), move |_| {
                format!("    int64_t e = {}(m, k, uni_hash_final({}));\n    if (e < 0) uni_missing_key(line, col);\n    return &m->vals[e];\n", find, hk)
            }),
            "slot" | "put" => {
                let dv = self.drop_stmt(v.as_ref().unwrap(), "&v");
                let (proto, found, ret) = if op == "slot" {
                    (format!("static {} *{}({} *m, {} k, {} v)", vt, name, ct, lkt, vt), format!("{{ {} return &m->vals[e]; }}", dv), "    return &m->vals[e];\n")
                } else if self.drop_runs_code(v.as_ref().unwrap(), &mut vec![]) {
                    // The old value is moved out before its drop runs, which may change the map.
                    let dold = self.drop_stmt(v.as_ref().unwrap(), "&old");
                    (format!("static void {}({} *m, {} k, {} v)", name, ct, lkt, vt), format!("{{ {} old = m->vals[e]; m->vals[e] = v; {} return; }}", vt, dold), "")
                } else {
                    let dold = self.drop_stmt(v.as_ref().unwrap(), "&m->vals[e]");
                    (format!("static void {}({} *m, {} k, {} v)", name, ct, lkt, vt), format!("{{ {} m->vals[e] = v; return; }}", dold), "")
                };
                self.helper(&name, proto, move |_| {
                    format!(
                        "    uint64_t h = uni_hash_final({});\n    int64_t e = {}(m, k, h);\n    if (e >= 0) {}\n    e = uni_map_add(&m->c, (void **)&m->keys, sizeof *m->keys, (void **)&m->vals, sizeof *m->vals, h);\n    m->keys[e] = {};\n    m->vals[e] = v;\n{}",
                        hk, find, found, own_key, ret
                    )
                })
            }
            "remove" => {
                let v = v.unwrap();
                let ot = Ty::Option(Box::new(v.clone()));
                let oc = self.c_type(&ot);
                let ptr = ot.is_nullable_ptr_option();
                let dk = self.drop_stmt(&k, "&m->keys[e]");
                self.helper(&name, format!("static {} {}({} *m, {} k)", oc, name, ct, lkt), move |_| {
                    let (none, some) = if ptr { ("NULL".to_string(), "m->vals[e]".to_string()) } else { (format!("({}){{0}}", oc), format!("({}){{ .has = true, .value = m->vals[e] }}", oc)) };
                    format!("    int64_t e = {}(m, k, uni_hash_final({}));\n    if (e < 0) return {};\n    {} r = {};\n    {}\n    uni_map_unlink(&m->c, (void **)&m->keys, sizeof *m->keys, (void **)&m->vals, sizeof *m->vals, e);\n    return r;\n", find, hk, none, oc, some, dk)
                })
            }
            "remove_item" => {
                let dk = self.drop_stmt(&k, "&m->keys[e]");
                self.helper(&name, format!("static bool {}({} *m, {} k)", name, ct, lkt), move |_| {
                    format!("    int64_t e = {}(m, k, uni_hash_final({}));\n    if (e < 0) return false;\n    {}\n    uni_map_unlink(&m->c, (void **)&m->keys, sizeof *m->keys, (void **)&m->vals, 0, e);\n    return true;\n", find, hk, dk)
                })
            }
            "insert" => {
                let view = if k == Ty::String { "uni_as_str(v)".to_string() } else { "v".to_string() };
                let hv = self.hash_expr(&lk, &view);
                let dv = self.drop_stmt(&k, "&v");
                self.helper(&name, format!("static bool {}({} *m, {} v)", name, ct, kt), move |_| {
                    format!(
                        "    uint64_t h = uni_hash_final({});\n    if ({}(m, {}, h) >= 0) {{ {} return false; }}\n    int64_t e = uni_map_add(&m->c, (void **)&m->keys, sizeof *m->keys, (void **)&m->vals, {}, h);\n    m->keys[e] = v;\n    return true;\n",
                        hv, find, view, dv, vs
                    )
                })
            }
            "clear" => {
                let dk = self.drop_stmt(&k, "&m->keys[e]");
                let dv = v.as_ref().map(|v| self.drop_stmt(v, "&m->vals[e]")).unwrap_or_default();
                self.helper(&name, format!("static void {}({} *m)", name, ct), move |_| {
                    format!("    for (int64_t e = 0; e < m->c.used; e++) if (m->c.hashes[e]) {{ {} {} }}\n    uni_map_reset(&m->c);\n", dk, dv)
                })
            }
            _ => unreachable!(),
        }
    }

    // ---------- interfaces ----------

    /// `Box<any I>`: the value's address and the method table of its concrete type.
    fn any_box_type(&mut self, i: usize) -> String {
        let iname = self.p.interfaces[i].name.clone();
        let name = format!("uni_Box_any_{}", iname);
        if self.defined.insert(name.clone()) {
            let vt = format!("uni_vt_{}", iname);
            let mut entries = String::from("void (*drop)(void *); void *(*copy)(void *); void (*fmt)(uni_out *, void *, bool); ");
            for m in self.p.interfaces[i].methods.clone() {
                let rt = self.c_type(&m.ret);
                let mut ps = vec!["void *".to_string()];
                for (mode, t) in &m.params {
                    let ct = self.c_type(t);
                    ps.push(if *mode == ParamMode::Mut { format!("{} *", ct) } else { ct });
                }
                entries.push_str(&format!("{} (*m_{})({}); ", rt, m.name, ps.join(", ")));
            }
            self.fwd.push_str(&format!("typedef struct {} {};\ntypedef struct {} {};\n", vt, vt, name, name));
            self.defs.push_str(&format!("struct {} {{ {}}};\nstruct {} {{ void *data; const {} *vt; }};\n", vt, entries, name, vt));
        }
        name
    }

    /// The method table for concrete type `t` boxed as `any I`.
    fn vtable(&mut self, t: &Ty, i: usize) -> String {
        let iname = self.p.interfaces[i].name.clone();
        let name = format!("uni_vt_{}_{}", iname, self.mangle(t));
        if !self.helpers.insert(name.clone()) {
            return name;
        }
        self.any_box_type(i);
        let fids = self.p.vtables.iter().find(|(vt, vi, _)| vt == t && *vi == i).map(|v| v.2.clone()).expect("vtable recorded");
        let ct = self.c_type(t);
        let mut code = String::new();
        let drop = self.drop_stmt(t, &format!("({} *)p", ct));
        code.push_str(&format!("static void {}_drop(void *p) {{ (void)p; {} }}\n", name, drop));
        let copy = self.copy_expr(t, &format!("(*({} *)p)", ct));
        code.push_str(&format!("static void *{}_copy(void *p) {{ {} *q = uni_alloc(sizeof *q); *q = {}; return q; }}\n", name, ct, copy));
        let fmt = self.fmt_stmt(t, "o", &format!("(*({} *)p)", ct), "nested");
        code.push_str(&format!("static void {}_fmt(uni_out *o, void *p, bool nested) {{ (void)nested; {} }}\n", name, fmt));
        let mut entries = vec![format!("{}_drop", name), format!("{}_copy", name), format!("{}_fmt", name)];
        let methods = self.p.interfaces[i].methods.clone();
        for (m, fid) in methods.iter().zip(fids) {
            self.need(fid);
            let f = &self.p.fns[fid];
            let rt = self.c_type(&m.ret);
            let mut ps = vec!["void *self".to_string()];
            let self_by_ref = f.params.first().map(|&p| f.locals[p].by_ref).unwrap_or(false);
            let self_own = m.self_mode == ParamMode::Own;
            // An async method's task keeps a copy of the value it is called on. With `own self`
            // the method takes the value, and the box it was in is freed.
            let recv = if self_own {
                format!("({{ {} v = *({} *)self; free(self); v; }})", ct, ct)
            } else if f.is_async && !self_by_ref {
                self.copy_expr(t, &format!("(*({} *)self)", ct))
            } else {
                format!("(*({} *)self)", ct)
            };
            let f = &self.p.fns[fid];
            let mut call_args = vec![if self_by_ref { format!("({} *)self", ct) } else { recv }];
            for (k, (mode, pt)) in m.params.iter().enumerate() {
                let pct = self.c_type(pt);
                let by_ref = f.params.get(k + 1).map(|&p| f.locals[p].by_ref).unwrap_or(false);
                if *mode == ParamMode::Mut {
                    ps.push(format!("{} *a{}", pct, k));
                    call_args.push(format!("a{}", k));
                } else {
                    ps.push(format!("{} a{}", pct, k));
                    call_args.push(if by_ref { format!("&a{}", k) } else { format!("a{}", k) });
                }
            }
            let call = format!("{}({})", f.c_name, call_args.join(", "));
            let body = if m.ret == Ty::Void { format!("{};", call) } else { format!("return {};", call) };
            code.push_str(&format!("static {} {}_{}({}) {{ {} }}\n", rt, name, m.name, ps.join(", "), body));
            entries.push(format!("{}_{}", name, m.name));
        }
        code.push_str(&format!("static const uni_vt_{} {} = {{ {} }};\n\n", iname, name, entries.join(", ")));
        self.protos.push_str(&format!("static const uni_vt_{} {};\n", iname, name));
        self.helpers_out.push_str(&code);
        name
    }

    fn dyn_call(&mut self, i: usize, mi: usize, args: &[ir::Arg], order: &[usize], ret: &Ty, span: Span) -> String {
        let bt = self.any_box_type(i);
        let mname = self.p.interfaces[i].methods[mi].name.clone();
        let d = self.fresh_name("d");
        // What the method is given is held while it runs, as in a direct call. An async
        // method's task has copies.
        let given: Vec<(&ir::Expr, ParamMode)> = if matches!(ret, Ty::Task(_)) { vec![] } else { args.iter().map(|a| (&a.expr, a.mode)).collect() };
        let (before, mut after, region) = self.call_guards(&given, span);
        self.note(|r| r.any = true);
        let mut recv = vec![if args[0].mode == ParamMode::Own { self.expr(&args[0].expr) } else { self.borrow(&args[0].expr) }];
        if args[0].mode != ParamMode::Own {
            after.push_str(&self.late_holds(&given[..given.len().min(1)], &mut recv, region));
        }
        let mut pre = format!("{}{} {} = {}; ", before, bt, d, recv[0]);
        let mut vals = vec![String::new(); args.len()];
        vals[0] = format!("{}.data", d);
        // The arguments after the receiver, as they are written (`ir::Order`).
        let rest: Vec<usize> = if order.is_empty() { (1..args.len()).collect() } else { order.iter().copied().filter(|&k| k != 0).collect() };
        for k in rest {
            let a = &args[k];
            let v = match a.mode {
                ParamMode::Mut => self.mut_arg(&a.expr),
                ParamMode::Own => self.expr(&a.expr),
                ParamMode::Read => self.borrow(&a.expr),
            };
            let t = self.c_type(&a.expr.ty);
            let h = self.fresh_name("h");
            let mut v = vec![v];
            if !given.is_empty() {
                after.push_str(&self.late_holds(&[given[k]], &mut v, region));
            }
            pre.push_str(&format!("{}{} {} = {}; ", t, if a.mode == ParamMode::Mut { " *" } else { "" }, h, v[0]));
            vals[k] = h;
        }
        if let Some(r) = region {
            self.close_region(r);
        }
        let call = format!("{}.vt->m_{}({})", d, mname, vals.join(", "));
        if after.is_empty() {
            return format!("({{ {}{}; }})", pre, call);
        }
        if matches!(ret, Ty::Void | Ty::Never) {
            return format!("({{ {}{}; {}}})", pre, call, after);
        }
        let (rt, r) = (self.c_type(ret), self.fresh_name("cr"));
        format!("({{ {}{} {} = {}; {}{}; }})", pre, rt, r, call, after, r)
    }

    // ---------- ordering ----------

    /// A C expression comparing `a` and `b`: negative, zero or positive.
    fn cmp_expr(&mut self, t: &Ty, a: &str, b: &str) -> String {
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Char | Ty::Bool => format!("((({}) > ({})) - (({}) < ({})))", a, b, a, b),
            Ty::Enum(id) if self.is_plain_enum(*id) => format!("((({}) > ({})) - (({}) < ({})))", a, b, a, b),
            Ty::Str => format!("uni_str_cmp({}, {})", a, b),
            Ty::String => format!("uni_str_cmp(uni_as_str({}), uni_as_str({}))", a, b),
            _ => {
                let name = format!("uni_ord_{}", self.mangle(t));
                let ct = self.c_type(t);
                let t = t.clone();
                self.helper(&name, format!("static int {}({} a, {} b)", name, ct, ct), move |g| {
                    let field = |g: &mut Self, ft: &Ty, x: String, y: String| -> String {
                        let c = g.cmp_expr(ft, &x, &y);
                        format!("    {{ int c = {}; if (c) return c; }}\n", c)
                    };
                    let mut body = String::new();
                    match &t {
                        Ty::Tuple(ts) => {
                            for (i, ft) in ts.iter().enumerate() {
                                body.push_str(&field(g, ft, format!("a.f{}", i), format!("b.f{}", i)));
                            }
                        }
                        Ty::Struct(id) => {
                            for f in &g.p.structs[*id].fields {
                                let n = field_name(&f.name);
                                body.push_str(&field(g, &f.ty, format!("a.{}", n), format!("b.{}", n)));
                            }
                        }
                        Ty::List(e) | Ty::Slice(e) => {
                            let c = g.cmp_expr(e, "a.ptr[i]", "b.ptr[i]");
                            body.push_str(&format!(
                                "    for (int64_t i = 0; i < a.len && i < b.len; i++) {{ int c = {}; if (c) return c; }}\n    return (a.len > b.len) - (a.len < b.len);\n",
                                c
                            ));
                        }
                        Ty::Array(e, n) => {
                            let c = g.cmp_expr(e, "a.a[i]", "b.a[i]");
                            body.push_str(&format!("    for (int64_t i = 0; i < {}; i++) {{ int c = {}; if (c) return c; }}\n", n, c));
                        }
                        Ty::Boxed(e) => {
                            let c = g.cmp_expr(e, "(*a)", "(*b)");
                            body.push_str(&format!("    return {};\n", c));
                        }
                        Ty::Shared(e, _) => {
                            let c = g.cmp_expr(e, "a->value", "b->value");
                            body.push_str(&format!("    return {};\n", c));
                        }
                        Ty::Option(e) => {
                            if is_ptr_box(e) {
                                let c = g.cmp_expr(e, "a", "b");
                                body.push_str(&format!("    if (!a || !b) return (a != NULL) - (b != NULL);\n    return {};\n", c));
                            } else {
                                let c = g.cmp_expr(e, "a.value", "b.value");
                                body.push_str(&format!("    if (!a.has || !b.has) return (int)a.has - (int)b.has;\n    return {};\n", c));
                            }
                        }
                        Ty::Result(v, e) => {
                            let ce = g.cmp_expr(e, "a.err", "b.err");
                            let cv = if **v == Ty::Void { "0".to_string() } else { g.cmp_expr(v, "a.ok", "b.ok") };
                            body.push_str(&format!("    if (a.is_err != b.is_err) return (int)a.is_err - (int)b.is_err;\n    return a.is_err ? {} : {};\n", ce, cv));
                        }
                        Ty::Enum(id) => {
                            let e = g.p.enums[*id].clone();
                            body.push_str("    if (a.tag != b.tag) return (a.tag > b.tag) - (a.tag < b.tag);\n    switch (a.tag) {\n");
                            for v in &e.variants {
                                if v.fields.is_empty() {
                                    continue;
                                }
                                body.push_str(&format!("    case {}_{}:\n", e.name, v.name));
                                for f in &v.fields {
                                    let n = field_name(&f.name);
                                    body.push_str(&field(g, &f.ty, format!("a.u.{}.{}", v.name, n), format!("b.u.{}.{}", v.name, n)));
                                }
                                body.push_str("        break;\n");
                            }
                            body.push_str("    default: break;\n    }\n");
                        }
                        _ => {}
                    }
                    body.push_str("    return 0;\n");
                    body
                });
                format!("{}({}, {})", name, a, b)
            }
        }
    }

    // ---------- program ----------

    fn run(mut self, info: &mut DevInfo) -> (Parts, Option<Seed>) {
        // Forward declarations of every user type; plain enums in full.
        for s in self.p.structs.iter().filter(|s| !s.is_abstract() && s.tparams.is_empty()) {
            self.fwd.push_str(&format!("typedef struct {} {};\n", s.c_name, s.c_name));
        }
        for e in &self.p.enums {
            if e.is_plain() {
                let names: Vec<String> = e.variants.iter().map(|v| format!("{}_{}", e.name, v.name)).collect();
                self.fwd.push_str(&format!("typedef enum {} {{ {} }} {};\n", e.name, names.join(", "), e.name));
            } else {
                self.fwd.push_str(&format!("typedef struct {} {};\n", e.name, e.name));
            }
        }
        // A library of changed functions defines only the types they use.
        for i in 0..self.p.structs.len() {
            if self.patch.is_none() && !self.p.structs[i].is_abstract() && self.p.structs[i].tparams.is_empty() {
                self.ensure_struct(i);
            }
        }
        for i in 0..self.p.enums.len() {
            if self.patch.is_some() || self.p.enums[i].is_abstract() {
                continue;
            }
            self.ensure_enum(i);
        }
        // Start from `main` (or the tests) and generate what it reaches.
        if self.patch.is_some() {
        } else if self.opts.test {
            for t in self.p.tests.clone() {
                self.need(t);
            }
            for b in self.p.benches.clone() {
                self.need(b);
            }
        } else if let Some(m) = self.p.main {
            self.need(m);
        }
        // C may call every `@export fn`, whether Uni calls it or not.
        for i in 0..self.p.fns.len() {
            if self.p.fns[i].export.is_some() && self.patch.is_none() {
                self.c_abi_fn(i);
            }
        }
        if self.patch.is_some() {
            for i in self.patch_ids.clone() {
                self.need(i);
            }
        } else if let Some(only) = self.only {
            // What is to be defined is found by name: the code that would have led to it
            // (a method reached only through `any`, say) is not generated here.
            for i in 0..self.p.fns.len() {
                if only.contains(&self.p.fns[i].c_name) {
                    self.need(i);
                }
            }
        }
        self.generate_needed();
        let mut main = if self.patch.is_some() { String::new() } else { self.main_fn() };
        if self.opts.android_app {
            main.push_str(include_str!("android_tls_dex.h"));
            main.push_str(include_str!("android_app.c"));
        }
        self.generate_needed();
        self.fn_texts.sort_by_key(|(i, _)| *i);
        // The whole program is known: the pieces of the `shared mut` checks are decided.
        let sites = self.decide_sites();
        for (_, t) in self.fn_texts.iter_mut() {
            *t = sites.apply(t);
        }
        main = sites.apply(&main);
        self.funcs = sites.apply(&self.funcs);
        self.helpers_out = sites.apply(&self.helpers_out);
        self.defs = sites.apply(&self.defs);
        self.protos = sites.apply(&self.protos);
        // The functions are kept apart from what is written after them (`tail`), so that a
        // build can put them in C files of their own (`units.rs`).
        let fn_texts = std::mem::take(&mut self.fn_texts);
        if self.opts.dev {
            self.fn_texts_all = fn_texts.clone();
        }
        let mut fn_protos = String::new();
        let selected: Vec<usize> = (0..self.p.fns.len()).filter(|&i| self.needed[i]).collect();
        for &i in &selected {
            let f = &self.p.fns[i];
            if f.is_extern {
                // Its own C name, bound to the C symbol, so it never clashes with a header's declaration.
                let ret = self.c_type(&f.ret);
                let params: Vec<String> = f.params.iter().map(|&p| self.c_type(&f.locals[p].ty)).collect();
                let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
                fn_protos.push_str(&format!("extern {} {}({}) __asm__(UNI_SYM(\"{}\"));\n", ret, f.c_name, params, f.name));
                continue;
            }
            let sig = self.signature(&self.p.fns[i]);
            fn_protos.push_str(&sig);
            fn_protos.push_str(";\n");
        }
        if self.patch.is_some() {
            main = self.dev_patch_main(&selected, &mut fn_protos, info);
        } else if self.opts.dev {
            main = self.dev_main(&main, &selected, &mut fn_protos, info);
        }
        // One function per kind of view, adding up the counters of the changes that would end
        // it, of those kept.
        for (fname, ty, path, deep, is_loop) in std::mem::take(&mut self.shared_checks) {
            let rt = self.rc_type(&ty);
            let mut sum = String::from("0");
            for k in self.check_reads(&ty, &path, deep, is_loop) {
                if let Some(n) = sites.ver.get(&(ty.clone(), k)) {
                    sum.push_str(&format!(" + p->ver[{}]", n));
                }
            }
            fn_protos.push_str(&format!("static uint32_t {}(void *q);\n", fname));
            self.funcs.push_str(&format!("static uint32_t {}(void *q) {{\n    {} *p = q;\n    (void)p;\n    return {};\n}}\n\n", fname, rt, sum));
        }
        // And one per kind of change, adding up the calls that hold what it would change.
        for (fname, ty, path, _deep) in std::mem::take(&mut self.shared_held_fns) {
            let rt = self.rc_type(&ty);
            let mut sum = String::from("0");
            for j in self.held_reads(&ty, &path) {
                if let Some(n) = sites.hold.get(&(ty.clone(), j)) {
                    sum.push_str(&format!(" + p->hold[{}]", n));
                }
            }
            fn_protos.push_str(&format!("static uint32_t {}(void *q);\n", fname));
            self.funcs.push_str(&format!("static uint32_t {}(void *q) {{\n    {} *p = q;\n    (void)p;\n    return {};\n}}\n\n", fname, rt, sum));
        }
        // And one per kind of view, adding up the calls that were given what it views as `mut`.
        for (fname, ty, path) in std::mem::take(&mut self.shared_lent_fns) {
            let rt = self.rc_type(&ty);
            let mut sum = String::from("0");
            for j in self.held_reads(&ty, &path) {
                if let Some(n) = sites.hold.get(&(ty.clone(), j)) {
                    sum.push_str(&format!(" + (p->hold[{}] >> 16)", n));
                }
            }
            fn_protos.push_str(&format!("static uint32_t {}(void *q);\n", fname));
            self.funcs.push_str(&format!("static uint32_t {}(void *q) {{\n    {} *p = q;\n    (void)p;\n    return {};\n}}\n\n", fname, rt, sum));
        }
        // And one per kind of place a `var` view given to a call may point into.
        for (fname, ty, j) in std::mem::take(&mut self.shared_hold_fns) {
            let rt = self.rc_type(&ty);
            let n = sites.hold[&(ty.clone(), j)];
            fn_protos.push_str(&format!("static void {}(void *q, int32_t d);\n", fname));
            self.funcs.push_str(&format!("static void {}(void *q, int32_t d) {{\n    uint32_t *h = &(({} *)q)->hold[{}];\n    if (d > 0) uni_hold_on(h, (uint32_t)d);\n    else uni_hold_off(h, (uint32_t)-d);\n}}\n\n", fname, rt, n));
        }
        while let Some(t) = self.pending_rc.pop().or_else(|| {
            // The types that waited for their definition, and the boxes they need.
            while let Some((name, t)) = self.pending_ptr.pop() {
                if self.declared_only.remove(&name) {
                    self.define_body(&name, &t);
                }
            }
            self.pending_rc.pop()
        }) {
            let name = format!("uni_Rc_{}", self.mangle(&t));
            let it = self.c_type(&t);
            let weak = if self.has_weak(&t) { "int64_t weak; " } else { "" };
            let n = sites.ver.keys().filter(|(c, _)| *c == t).count();
            let mut ver = if n > 0 { format!(" uint32_t ver[{}];", n) } else { String::new() };
            let m = sites.hold.keys().filter(|(c, _)| *c == t).count();
            if m > 0 {
                ver.push_str(&format!(" uint32_t hold[{}];", m));
            }
            self.defs.push_str(&format!("struct {} {{ int64_t strong; {}{} value;{} }};\n", name, weak, it, ver));
        }
        // A reloadable build has every part of the runtime: the host defines the runtime's
        // state, and a later version may use a part the first one did not.
        let all = self.opts.dev;
        let mut runtime = String::new();
        if self.c_callbacks {
            runtime.push_str("#define UNI_C_CALLBACKS 1\n");
        }
        if self.opts.test && !self.p.skip_waits.is_empty() {
            runtime.push_str("#define UNI_SKIP_WAITS 1\n");
        }
        runtime.push_str(RUNTIME);
        if all || self.p.uses_async || self.uses_sync || self.uses_std {
            runtime.push_str(RUNTIME_ASYNC);
        }
        if all || self.uses_sync {
            runtime.push_str(RUNTIME_SYNC);
        }
        if all || self.uses_map {
            runtime.push_str(RUNTIME_MAP);
        }
        if all || self.uses_std {
            runtime.push_str(RUNTIME_STD);
        }
        // Not for `all`: it has no state.
        if self.uses_math {
            runtime.push_str(RUNTIME_MATH);
        }
        if self.opts.dev {
            runtime.push_str(RUNTIME_DEV);
        }
        let mut prelude = String::new();
        if !self.p.c_headers.is_empty() {
            prelude.push_str("\n/* ---------- imported C headers ---------- */\n");
            // A header's object-like macros would rewrite the generated C wherever it writes a
            // name of Uni's own: X11's `#define Bool int` turns an enum's `Bool` variant (a
            // member of its union) into `int`. So each variant's name that the headers make a
            // macro of is undone after them, unless it was a macro before them (the C library's
            // or the runtime's) or the program reads it through `c.` (a constant the header
            // defines, or a field of one of its structs).
            let mut names: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for e in &self.p.enums {
                for v in &e.variants {
                    names.insert(v.name.as_str());
                }
            }
            for fields in self.p.c_records.values() {
                for (f, _) in fields {
                    names.remove(f.as_str());
                }
            }
            for n in &self.c_names {
                names.remove(n.as_str());
            }
            let names: Vec<&str> = names.into_iter().filter(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect();
            for n in &names {
                prelude.push_str(&format!("#ifdef {n}\n#define UNI_MACRO_BEFORE_{n}\n#endif\n"));
            }
            for h in &self.p.c_headers {
                prelude.push_str(&format!("#include \"{}\"\n", h));
            }
            for n in &names {
                prelude.push_str(&format!("#if defined({n}) && !defined(UNI_MACRO_BEFORE_{n})\n#undef {n}\n#endif\n"));
            }
        }
        if self.p.fns.iter().any(|f| f.is_extern || f.export.is_some()) {
            prelude.push_str(UNI_SYM_MACROS);
        }
        let seed = if self.opts.dev {
            self.shared_part(&Ty::Void);
            let seed = Seed {
                weak_types: std::mem::take(&mut self.weak_types),
                atomic_types: std::mem::take(&mut self.atomic_types),
                shared_parts: self.shared_parts.take().unwrap_or_default(),
                shared_changes: std::mem::take(&mut self.shared_changes),
                shared_holds: std::mem::take(&mut self.shared_holds),
                c_names: std::mem::take(&mut self.c_names),
                runtime: runtime.clone(),
                prelude: prelude.clone(),
            };
            Some(seed)
        } else {
            None
        };
        // A library of changed functions reads the runtime and the headers as the whole
        // program did.
        let (runtime, prelude) = match self.patch {
            Some(s) => (s.runtime.clone(), s.prelude.clone()),
            None => (runtime, prelude),
        };
        let tail = std::mem::take(&mut self.funcs);
        (Parts { runtime, prelude, fwd: self.fwd, defs: self.defs, protos: self.protos + &fn_protos, helpers: self.helpers_out, fns: fn_texts, tail, main }, seed)
    }

    fn need(&mut self, f: usize) {
        if !self.needed[f] {
            self.needed[f] = true;
            self.queue.push(f);
        }
    }

    /// Generates every function waiting in the queue, and whatever they call in turn. Each
    /// round first finds everything reachable through calls, then generates it in the order
    /// of the source: the order helpers are first needed in decides the order they are
    /// written in, and with it what the C compiler inlines into what.
    fn generate_needed(&mut self) {
        loop {
            let mut stack = std::mem::take(&mut self.queue);
            if stack.is_empty() {
                break;
            }
            let mut batch = vec![];
            while let Some(i) = stack.pop() {
                batch.push(i);
                // A library of changed functions calls the others through the function
                // table: they are declared, not followed.
                if self.patch.is_some() && !self.patch_ids.contains(&i) {
                    continue;
                }
                let mut found = vec![];
                ir::walk_block(&self.p.fns[i].body, &mut |e| match &e.kind {
                    K::Call(f, _, _, _) | K::FnRef(f, _) | K::CFnRef(f) => found.push(*f),
                    K::Closure(c) => found.push(c.fid),
                    _ => {}
                });
                for f in found {
                    if !self.needed[f] {
                        self.needed[f] = true;
                        if self.patch.is_none() || self.patch_ids.contains(&f) {
                            stack.push(f);
                        }
                    }
                }
            }
            batch.sort();
            for i in batch {
                if self.only.is_some_and(|o| !o.contains(&self.p.fns[i].c_name)) || (self.patch.is_some() && !self.patch_ids.contains(&i)) {
                    continue;
                }
                if !self.p.fns[i].is_extern {
                    if self.opts.dev {
                        // Temporaries are numbered from one in each function, so a change
                        // to one function leaves the text of the others as it was.
                        self.tmp = 0;
                    }
                    // Kept apart, so the functions can be written in the order of the source.
                    let start = self.funcs.len();
                    self.function(i);
                    let text = self.funcs.split_off(start);
                    self.fn_texts.push((i, text));
                }
            }
        }
    }

    /// Whether a value of type `t` may be inside a `shared mut` object of the program, so
    /// that a pointer to it may not be the only way to it.
    fn shared_part(&mut self, t: &Ty) -> bool {
        if self.shared_parts.is_none() {
            let mut objects: Vec<Ty> = vec![];
            for f in &self.p.fns {
                for l in &f.locals {
                    shared_mut_objects(&l.ty, &mut objects);
                }
                shared_mut_objects(&f.ret, &mut objects);
            }
            for s in &self.p.structs {
                for fl in &s.fields {
                    shared_mut_objects(&fl.ty, &mut objects);
                }
            }
            for e in &self.p.enums {
                for v in &e.variants {
                    for fl in &v.fields {
                        shared_mut_objects(&fl.ty, &mut objects);
                    }
                }
            }
            let mut parts = HashSet::new();
            while let Some(t) = objects.pop() {
                if !parts.insert(t.clone()) {
                    continue;
                }
                match &t {
                    Ty::Struct(id) => objects.extend(self.p.structs[*id].fields.iter().map(|f| f.ty.clone())),
                    Ty::Enum(id) => objects.extend(self.p.enums[*id].variants.iter().flat_map(|v| v.fields.iter().map(|f| f.ty.clone()))),
                    // What an `any` value may be.
                    Ty::Any(_) => objects.extend(self.p.vtables.iter().map(|v| v.0.clone())),
                    Ty::Shared(_, _) | Ty::Weak(_, _) => {}
                    _ => objects.extend(type_children(&t).into_iter().cloned()),
                }
            }
            self.shared_parts = Some(parts);
        }
        self.shared_parts.as_ref().map(|p| p.contains(t)).unwrap_or(true)
    }

    fn signature(&mut self, f: &Function) -> String {
        let mut ret = if f.is_async { "uni_task *".to_string() } else { self.c_type(&f.ret) };
        if f.ret_ref {
            ret.push_str(" *");
        }
        let mut params = vec![];
        if f.closure.is_some() {
            params.push("void *_envp".to_string());
        }
        for &p in &f.params {
            let l = &f.locals[p];
            let ct = self.c_type(&l.ty);
            let decl = match l.kind {
                // A place inside a `shared mut` object may also be reached through a handle
                // while the call runs, so the pointer is only `restrict` where it cannot be.
                LocalKind::Param(ParamMode::Mut) if !self.shared_part(&l.ty) => format!("{} *restrict {}", ct, l.c_name),
                _ if l.by_ref => format!("{} *{}", ct, l.c_name),
                _ => format!("{} {}", ct, l.c_name),
            };
            params.push(decl);
        }
        if params.is_empty() {
            params.push("void".into());
        }
        let mut attrs = String::new();
        if f.noinline {
            attrs.push_str("__attribute__((noinline)) ");
        }
        if f.inline {
            attrs.push_str("inline ");
        }
        if f.reorder {
            attrs.push_str("UNI_REORDER_ATTR ");
        }
        // In a reloadable build the name is in parentheses: `name(...)` is a macro that
        // calls through the function table, and must not expand where it is declared.
        // Closures are numbered as they are found, so one version's are not another's: they
        // are called directly and keep the code they were made with.
        if self.opts.dev {
            let cast = format!("{} (*)({})", ret, params.join(", "));
            if !self.dev_casts.iter().any(|(n, _)| *n == f.c_name) {
                if let Some(caps) = &f.closure {
                    // The stub a closure value points at. What it captures is part of the
                    // table's key: a closure made with other captures keeps its own code.
                    let names: Vec<String> = params.iter().map(|p| p.rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string()).collect();
                    let ps = &params;
                    let env: Vec<String> = caps.iter().map(|&(id, by_ref)| format!("{}{} {}", self.c_type(&f.locals[id].ty), if by_ref { "*" } else { "" }, f.locals[id].c_name)).collect();
                    self.dev_stubs.push_str(&format!("static {} {}_stub({}) {{ {}{}({}); }}\n", ret, f.c_name, ps.join(", "), if ret == "void" { "" } else { "return " }, f.c_name, names.join(", ")));
                    self.dev_casts.push((f.c_name.clone(), format!("{}/*{}*/", cast, env.join(";"))));
                } else {
                    self.dev_casts.push((f.c_name.clone(), cast));
                }
            }
            return format!("static {}{} ({})({})", attrs, ret, f.c_name, params.join(", "));
        }
        format!("static {}{} {}({})", attrs, ret, f.c_name, params.join(", "))
    }

    /// A description of a type's whole layout: two versions of a program can share a value
    /// only if this is the same in both.
    fn layout_of(&mut self, t: &Ty, seen: &mut Vec<Ty>) -> String {
        match t {
            Ty::Struct(id) => {
                let name = self.p.structs[*id].c_name.clone();
                if seen.contains(t) {
                    return name;
                }
                seen.push(t.clone());
                let fields: Vec<(String, Ty)> = self.p.structs[*id].fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect();
                let parts: Vec<String> = fields.iter().map(|(n, ft)| format!("{}:{}", n, self.layout_of(ft, seen))).collect();
                seen.pop();
                format!("{}{{{}}}", name, parts.join(","))
            }
            Ty::Enum(id) => {
                let name = self.p.enums[*id].name.clone();
                if seen.contains(t) {
                    return name;
                }
                seen.push(t.clone());
                let variants: Vec<(String, Vec<Ty>)> = self.p.enums[*id].variants.iter().map(|v| (v.name.clone(), v.fields.iter().map(|f| f.ty.clone()).collect())).collect();
                let parts: Vec<String> = variants.iter().map(|(n, fs)| format!("{}({})", n, fs.iter().map(|ft| self.layout_of(ft, seen)).collect::<Vec<_>>().join(","))).collect();
                seen.pop();
                format!("{}[{}]", name, parts.join("|"))
            }
            Ty::List(e) | Ty::Slice(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Ptr(e) | Ty::Iter(e) | Ty::Range(e) => {
                format!("{}<{}>", self.c_type(t), self.layout_of(e, seen))
            }
            Ty::Array(e, n) => format!("[{};{}]", self.layout_of(e, seen), n),
            Ty::Shared(e, _) | Ty::Weak(e, _) => format!("{}<{}>", self.c_type(t), self.layout_of(e, seen)),
            Ty::Result(a, b) | Ty::Map(a, b) => format!("{}<{},{}>", self.c_type(t), self.layout_of(a, seen), self.layout_of(b, seen)),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|x| self.layout_of(x, seen)).collect::<Vec<_>>().join(",")),
            // A function value is code of the version that made it; its type is its shape.
            other => self.c_type(other),
        }
    }

    /// The end of a reloadable build's C: the program's `main` as a function any version
    /// can supply, the layouts of its types, the function table, and the entry point that
    /// installs this version.
    fn dev_main(&mut self, main: &str, selected: &[usize], fn_protos: &mut String, info: &mut DevInfo) -> String {
        let body_at = main.find("    /*body*/\n").expect("main has a body");
        let (init, body) = (&main["int main(int argc, char **argv) {\n".len()..body_at], &main[body_at + "    /*body*/\n".len()..]);
        let mut out = format!("static int uni_program_main(void) {{\n{}\n", body);
        // Layouts, for carrying state from one version to the next.
        let structs: Vec<usize> = (0..self.p.structs.len()).filter(|i| !self.p.structs[*i].is_abstract() && self.p.structs[*i].tparams.is_empty()).collect();
        let mut rows = vec![];
        for &i in &structs {
            let st = &self.p.structs[i];
            if !self.user_done.contains(&Ty::Struct(i)) {
                continue;
            }
            let mut fields = vec![];
            for f in &st.fields {
                let layout = self.layout_of(&f.ty, &mut vec![]);
                let ct = self.c_type(&f.ty);
                fields.push(format!("{{ {}, {}, UINT64_C({}), offsetof({}, {}), sizeof((({} *)0)->{}) }}", c_string(f.name.as_bytes()), c_string(ct.as_bytes()), fnv(&layout), st.c_name, field_name(&f.name), st.c_name, field_name(&f.name)));
            }
            let whole = self.layout_of(&Ty::Struct(i), &mut vec![]);
            if !fields.is_empty() {
                out.push_str(&format!("static const uni_dev_field uni_dev_fields_{}[] = {{ {} }};\n", st.c_name, fields.join(", ")));
            }
            rows.push(format!("{{ {}, UINT64_C({}), sizeof({}), {}, {} }}", c_string(st.c_name.as_bytes()), fnv(&whole), st.c_name, fields.len(), if fields.is_empty() { "NULL".to_string() } else { format!("uni_dev_fields_{}", st.c_name) }));
        }
        out.push_str(&format!("static const uni_dev_type uni_dev_types[] = {{ {} }};\n", if rows.is_empty() { "{ \"\", 0, 0, 0, NULL }".to_string() } else { rows.join(", ") }));
        out.push_str(&format!("static const uni_dev_unit uni_dev_this = {{ uni_dev_types, {}, uni_program_main }};\n", rows.len()));
        // The function table: one cell per function, shared by every version loaded.
        let casts = std::mem::take(&mut self.dev_casts);
        let mut slots: Vec<(String, String)> = vec![];
        for &i in selected {
            let f = &self.p.fns[i];
            if f.is_extern {
                continue;
            }
            if let Some((_, cast)) = casts.iter().find(|(n, _)| *n == f.c_name) {
                if !slots.iter().any(|(n, _)| *n == f.c_name) {
                    slots.push((f.c_name.clone(), cast.clone()));
                }
            }
        }
        fn_protos.push_str(&format!("static void **uni_slot_v[{}];\n", slots.len().max(1)));
        let mut install = String::new();
        for (k, (name, cast)) in slots.iter().enumerate() {
            // A function whose signature changed gets a cell of its own: code still running
            // with the old one keeps calling the old function.
            fn_protos.push_str(&format!("#define {}(...) (({})(*uni_slot_v[{}]))(__VA_ARGS__)\n", name, cast, k));
            install.push_str(&format!("    uni_slot_v[{}] = uni_dev_slot({});\n", k, c_string(format!("{}:{:x}", name, fnv(cast)).as_bytes())));
            if self.only.is_none_or(|o| o.contains(name)) {
                install.push_str(&format!("    __atomic_store_n(uni_slot_v[{}], (void *){}, __ATOMIC_RELEASE);\n", k, name));
            }
            let text = self.fn_texts_all.iter().find(|(i, _)| self.p.fns[*i].c_name == *name).map(|(_, t)| fnv(t)).unwrap_or(0);
            info.fns.push((name.clone(), text, fnv(cast)));
        }
        fn_protos.push_str(&std::mem::take(&mut self.dev_stubs));
        self.dev_lines(&mut install, fn_protos);
        self.dev_helpers(&mut install, info);
        out.push_str(&format!(
            "__attribute__((visibility(\"default\"))) void uni_dev_entry(void) {{\n{}{}    uni_dev_current = &uni_dev_this;\n}}\n#ifdef UNI_DEV_HOST\nint main(int argc, char **argv) {{\n{}    return uni_dev_main(uni_dev_entry);\n}}\n#endif\n",
            install,
            init.replace("    uni_init(argc, argv, ", "    uni_source_path = (").lines().filter(|l| !l.contains("uni_source_path = (")).map(|l| format!("{}\n", l)).collect::<String>(),
            init.lines().filter(|l| l.contains("uni_init(")).map(|l| format!("{}\n", l)).collect::<String>(),
        ));
        // What `uni dev` compares between versions.
        for i in 0..self.p.structs.len() {
            if !self.p.structs[i].is_abstract() && self.p.structs[i].tparams.is_empty() {
                let l = self.layout_of(&Ty::Struct(i), &mut vec![]);
                info.layouts.push((self.p.structs[i].c_name.clone(), l));
            }
        }
        for i in 0..self.p.enums.len() {
            if !self.p.enums[i].is_abstract() {
                let l = self.layout_of(&Ty::Enum(i), &mut vec![]);
                info.layouts.push((self.p.enums[i].name.clone(), l));
            }
        }
        if let Some(m) = self.p.main {
            // `main` is not replaced in a running program.
            let text = self.fn_texts_all.iter().find(|(i, _)| *i == m).map(|(_, t)| t.clone()).unwrap_or_default();
            info.main_hash = fnv(&text);
            info.is_async = self.p.fns[m].is_async;
        }
        info.keeps_state = self.dev_keeps;
        out
    }

    /// The entry point of a library with new code for some functions (`generate_dev_patch`):
    /// it points their cells at the new code. The program's `main` and types are the ones
    /// running.
    fn dev_patch_main(&mut self, selected: &[usize], fn_protos: &mut String, info: &mut DevInfo) -> String {
        let casts = std::mem::take(&mut self.dev_casts);
        let mut slots: Vec<(String, String)> = vec![];
        for &i in selected {
            let f = &self.p.fns[i];
            if f.is_extern {
                continue;
            }
            if let Some((_, cast)) = casts.iter().find(|(n, _)| *n == f.c_name) {
                if !slots.iter().any(|(n, _)| *n == f.c_name) {
                    slots.push((f.c_name.clone(), cast.clone()));
                }
            }
        }
        fn_protos.push_str(&format!("static void **uni_slot_v[{}];\n", slots.len().max(1)));
        let mut install = String::new();
        for (k, (name, cast)) in slots.iter().enumerate() {
            fn_protos.push_str(&format!("#define {}(...) (({})(*uni_slot_v[{}]))(__VA_ARGS__)\n", name, cast, k));
            install.push_str(&format!("    uni_slot_v[{}] = uni_dev_slot({});\n", k, c_string(format!("{}:{:x}", name, fnv(cast)).as_bytes())));
            if self.only.is_some_and(|o| o.contains(name)) {
                install.push_str(&format!("    __atomic_store_n(uni_slot_v[{}], (void *){}, __ATOMIC_RELEASE);\n", k, name));
                let text = self.fn_texts_all.iter().find(|(i, _)| self.p.fns[*i].c_name == *name).map(|(_, t)| fnv(t)).unwrap_or(0);
                info.fns.push((name.clone(), text, fnv(cast)));
            }
        }
        fn_protos.push_str(&std::mem::take(&mut self.dev_stubs));
        self.dev_lines(&mut install, fn_protos);
        self.dev_helpers(&mut install, info);
        info.calls = slots.iter().map(|(n, _)| n.clone()).collect();
        format!("__attribute__((visibility(\"default\"))) void uni_dev_entry(void) {{\n{}}}\n", install)
    }

    /// The cells of helpers: those this unit defines are put in theirs, and those it borrows
    /// (`helper`) are found.
    fn dev_helpers(&mut self, install: &mut String, info: &mut DevInfo) {
        for (key, name) in &self.own_helpers {
            install.push_str(&format!("    *uni_dev_slot({}) = (void *){};\n", c_string(format!("@h:{}", key).as_bytes()), name));
        }
        for (k, key) in self.borrowed.iter().enumerate() {
            install.push_str(&format!("    uni_h_v[{}] = uni_dev_slot({});\n", k, c_string(format!("@h:{}", key).as_bytes())));
        }
        self.fwd.push_str(&format!("static void **uni_h_v[{}];\n", self.borrowed.len().max(1)));
        info.helpers = self.own_helpers.iter().map(|(k, _)| k.clone()).collect();
    }

    /// The first line of a function written in one of the program's own files, as panics
    /// count lines (`loc`), or `None` for the standard library's and those the compiler wrote.
    fn dev_first_line(&self, f: &Function) -> Option<usize> {
        first_line(self.src, f)
    }

    /// Under `uni dev`, a function of the program's own files counts the lines of its panics
    /// from its first line, which a cell of the function table holds (`loc`): a change that
    /// moves a function leaves its code as it was, and a new version only sets the cell. The
    /// cells of the functions defined here, and the first line of every function.
    fn dev_lines(&self, install: &mut String, fn_protos: &mut String) {
        let mut k = 0;
        for (i, _) in &self.fn_texts_all {
            let f = &self.p.fns[*i];
            if self.dev_first_line(f).is_some() {
                fn_protos.push_str(&format!("#define uni_lb_{} (*(intptr_t *)uni_lb_v[{}])\n", f.c_name, k));
                install.push_str(&format!("    uni_lb_v[{}] = uni_dev_slot({});\n", k, c_string(format!("@line:{}", f.c_name).as_bytes())));
                k += 1;
            }
        }
        fn_protos.push_str(&format!("static void **uni_lb_v[{}];\n", k.max(1)));
        for f in &self.p.fns {
            if !f.tparams.is_empty() || f.is_extern {
                continue;
            }
            if let Some(line) = self.dev_first_line(f) {
                install.push_str(&format!("    *(intptr_t *)uni_dev_slot({}) = {};\n", c_string(format!("@line:{}", f.c_name).as_bytes()), line));
            }
        }
    }

    /// A source path as the program shows it in a panic. A release build holds no path of the
    /// machine that built it, so a path inside the current folder is given from there.
    fn shown_path(&self, path: &str) -> String {
        let cwd = std::env::current_dir().ok().filter(|_| self.opts.release);
        let inside = cwd.and_then(|d| std::path::Path::new(path).strip_prefix(d).ok().map(|p| p.display().to_string()));
        c_string(inside.as_deref().unwrap_or(path).as_bytes())
    }

    fn main_fn(&mut self) -> String {
        let path = self.shown_path(&self.src.path);
        let mut s = String::from("int main(int argc, char **argv) {\n");
        s.push_str(&format!("    uni_init(argc, argv, {});\n", path));
        if self.src.files.len() > 1 {
            let others: Vec<String> = self.src.files[1..].iter().map(|f| self.shown_path(&f.path)).collect();
            s.push_str(&format!("    static const char *const uni_files[] = {{ {} }};\n    uni_source_files = uni_files;\n", others.join(", ")));
        }
        if self.opts.dev {
            s.push_str("    /*body*/\n");
        }
        if self.opts.test {
            // `uni test --filter TEXT` runs only the tests whose names contain TEXT;
            // `UNI_TEST_ONLY=N` runs only the Nth test, and says nothing but its exit status,
            // for `uni test`, which runs each test in a process of its own.
            s.push_str("    int passed = 0, failed = 0;\n    const char *uni_filter = getenv(\"UNI_TEST_FILTER\");\n    const char *uni_only_s = getenv(\"UNI_TEST_ONLY\");\n    int uni_only = uni_only_s ? atoi(uni_only_s) : -1;\n    if (uni_only >= 0) uni_test_quiet = 1;\n");
            // `uni bench`: every `@bench` function, timed, instead of the tests.
            s.push_str("    if (getenv(\"UNI_BENCH\")) {\n");
            for &b in &self.p.benches {
                let f = &self.p.fns[b];
                let name = c_string(f.name.as_bytes());
                s.push_str(&format!("        if (!uni_filter || strstr({}, uni_filter)) uni_bench_run({}, {});\n", name, name, f.c_name));
            }
            s.push_str("        return 0;\n    }\n");
            for (n, &t) in self.p.tests.iter().enumerate() {
                let f = &self.p.fns[t];
                let name = c_string(f.is_test.clone().unwrap_or_default().as_bytes());
                s.push_str(&format!("    if (uni_only >= 0 ? uni_only == {} : (!uni_filter || strstr({}, uni_filter)))\n", n, name));
                let rt = self.c_type(&f.ret);
                let (skip, waits) = if self.p.skip_waits.contains(&t) { ("    uni_skip_waits = true;\n", "    uni_skip_waits = false;\n") } else { ("", "") };
                s.push_str(&format!(
                    "    {{\n{skip}    int64_t started = uni_clock_ns();\n    uni_test_active = 1;\n    int left = setjmp(uni_test_jmp);\n    if (left == 0) {{\n        {} r = {}();\n        uni_test_active = 0;\n        if (r.is_err) {{\n            uni_test_line(false, {}, started); failed++;\n            uni_error_prefix(); uni_write_locked(&uni_stderr_v, uni_as_str(r.err.message)); fputc('\\n', stderr);\n            uni_string_drop(&r.err.message);\n        }} else {{\n            uni_test_line(true, {}, started); passed++;\n        }}\n    }} else if (left == 2) {{\n        uni_test_active = 0;\n    }} else {{\n        uni_test_active = 0;\n        uni_test_line(false, {}, started); failed++;\n    }}\n{waits}    }}\n",
                    rt, f.c_name, name, name, name
                ));
            }
            s.push_str("    if (!uni_test_quiet) printf(\"%d passed, %d failed\\n\", passed, failed);\n    return failed ? 1 : 0;\n}\n");
            return s;
        }
        let main = self.p.main.expect("main checked");
        let f = &self.p.fns[main];
        if f.is_async {
            s.push_str(&format!("    uni_task *mt = {}();\n    uni_run(mt);\n", f.c_name));
            if f.ret == Ty::Void {
                s.push_str("    uni_task_drop(&mt);\n    return 0;\n}\n");
            } else {
                let rt = self.c_type(&f.ret);
                s.push_str(&format!(
                    "    {} r = *({} *)uni_task_take(mt);\n    uni_task_drop(&mt);\n    if (r.is_err) {{\n        uni_error_prefix();\n        uni_write_locked(&uni_stderr_v, uni_as_str(r.err.message));\n        fputc('\\n', stderr);\n        uni_string_drop(&r.err.message);\n        return 1;\n    }}\n    return 0;\n}}\n",
                    rt, rt
                ));
            }
            return s;
        }
        if f.ret == Ty::Void {
            s.push_str(&format!("    {}();\n    return 0;\n}}\n", f.c_name));
        } else {
            let rt = self.c_type(&f.ret);
            s.push_str(&format!(
                "    {} r = {}();\n    if (r.is_err) {{\n        uni_error_prefix();\n        uni_write_locked(&uni_stderr_v, uni_as_str(r.err.message));\n        fputc('\\n', stderr);\n        uni_string_drop(&r.err.message);\n        return 1;\n    }}\n    return 0;\n}}\n",
                rt, f.c_name
            ));
        }
        s
    }

    fn function(&mut self, fid: usize) {
        if self.p.fns[fid].is_async {
            return self.async_function(fid);
        }
        let f = &self.p.fns[fid];
        self.f = Some(f);
        self.tmp = 0;
        self.out = String::new();
        self.ind = 1;
        self.temps = vec![];
        self.origins = HashMap::new();
        self.mut_via = HashMap::new();
        self.handle_depth = None;
        let region = self.open_region();
        self.fn_regions.insert(fid, region);
        self.view_regions = vec![region];
        let sig = self.signature(f);
        let mut param_scope = Scope { drops: vec![], loop_body: false, temp_depth: 0 };
        for &p in &f.params {
            let l = &f.locals[p];
            if l.kind == LocalKind::Param(ParamMode::Own) && self.owned(&l.ty) {
                param_scope.drops.push((l.c_name.clone(), l.ty.clone()));
            }
        }
        self.scopes = vec![param_scope];
        if f.reorder {
            self.line("UNI_REORDER_BEGIN");
        }
        if let Some(caps) = &f.closure {
            if !caps.is_empty() {
                let env = self.env_struct(f);
                self.line(&format!("struct {} *_env = _envp;", env));
            } else {
                self.line("(void)_envp;");
            }
        }
        self.block(&f.body, false);
        if !always_returns(&f.body) {
            let c = self.cleanup(Exit::Return);
            for l in c {
                self.line(&l);
            }
            if matches!(&f.ret, Ty::Result(v, _) if **v == Ty::Void) {
                let rt = self.c_type(&f.ret);
                self.line(&format!("return ({}){{0}};", rt));
            }
        }
        let body = std::mem::take(&mut self.out);
        self.funcs.push_str(&format!("{} {{\n{}}}\n\n", sig, body));
        self.close_region(region);
        self.f = None;
    }

    /// An `async fn`: a frame holding every local, a constructor that starts the task, and a
    /// poll function that runs until the next `await` that has to wait.
    fn async_function(&mut self, fid: usize) {
        let f = &self.p.fns[fid];
        self.f = Some(f);
        self.tmp = 0;
        self.out = String::new();
        self.ind = 1;
        self.temps = vec![];
        self.origins = HashMap::new();
        self.mut_via = HashMap::new();
        self.handle_depth = None;
        let region = self.open_region();
        self.fn_regions.insert(fid, region);
        self.view_regions = vec![region];
        self.async_mode = true;
        self.frame_fields = vec![];
        self.resume_points = 0;
        self.shared_cleanups = vec![];
        self.shared_cleanup_code = String::new();
        let mut param_scope = Scope { drops: vec![], loop_body: false, temp_depth: 0 };
        let mut params = vec![];
        for &p in &f.params {
            let l = &f.locals[p];
            let ct = self.c_type(&l.ty);
            self.frame_field(&ct, &l.c_name);
            params.push((ct, l.c_name.clone()));
            if l.kind == LocalKind::Param(ParamMode::Own) && self.owned(&l.ty) {
                param_scope.drops.push((format!("F->{}", l.c_name), l.ty.clone()));
            }
        }
        self.scopes = vec![param_scope];
        self.line("switch (t->state) {");
        self.line("case 0:;");
        // Cancelled before it started: only the arguments need freeing.
        let start = self.cleanup(Exit::Return).join(" ");
        self.line(&format!("if (t->cancelled) {{ {} t->result_taken = true; return 1; }}", start));
        self.block(&f.body, false);
        if !always_returns(&f.body) {
            let c = self.cleanup(Exit::Return);
            for l in c {
                self.line(&l);
            }
            if matches!(&f.ret, Ty::Result(v, _) if **v == Ty::Void) {
                let rt = self.c_type(&f.ret);
                self.line(&format!("F->result = ({}){{0}};", rt));
            }
            self.line("return 1;");
        }
        self.line("}");
        self.line("return 1;");
        let body = std::mem::take(&mut self.out);
        self.async_mode = false;
        let frame = format!("uni_frame_{}", f.c_name);
        let mut fields = String::new();
        let has_result = f.ret != Ty::Void;
        if has_result {
            let rt = self.c_type(&f.ret);
            fields.push_str(&format!("    {} result;\n", rt));
        }
        for (ct, n) in std::mem::take(&mut self.frame_fields) {
            fields.push_str(&format!("    {} {};\n", ct, n));
        }
        self.defs.push_str(&format!("struct {} {{\n    uni_task hdr;\n{}}};\n", frame, fields));
        let poll = format!("uni_poll_{}", f.c_name);
        let cleanups = std::mem::take(&mut self.shared_cleanup_code);
        self.shared_cleanups = vec![];
        self.funcs.push_str(&cleanups);
        self.funcs.push_str(&format!("static int {}(uni_task *t) {{\n    struct {} *F = (struct {} *)t;\n{}}}\n\n", poll, frame, frame, body));
        let sig = self.signature(f);
        let mut ctor = format!("{} {{\n    struct {} *F = (struct {} *)uni_task_new(sizeof *F, {});\n", sig, frame, frame, poll);
        for (_, n) in &params {
            ctor.push_str(&format!("    F->{} = {};\n", n, n));
        }
        if has_result {
            let rd = self.result_drop(&f.ret.clone());
            ctor.push_str(&format!("    F->hdr.result = &F->result;\n    F->hdr.drop_result = {};\n", rd));
        }
        ctor.push_str("    return &F->hdr;\n}\n\n");
        self.funcs.push_str(&ctor);
        self.protos.push_str(&format!("static int {}(uni_task *t);\n", poll));
        self.close_region(region);
        self.f = None;
    }

    // ---------- statements ----------

    fn line(&mut self, s: &str) {
        // With `-g`, every line of C says which Uni line it belongs to; otherwise the lines
        // after a statement's first would count on into the Uni lines below it.
        if let Some(d) = &self.cur_line {
            if !self.out.is_empty() && !self.out.ends_with('\n') {
                self.out.push('\n');
            }
            self.out.push_str(d);
        }
        for _ in 0..self.ind {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn fresh_name(&mut self, prefix: &str) -> String {
        self.tmp += 1;
        format!("_{}{}", prefix, self.tmp)
    }

    /// The declaration of a statement temporary. A `Poison` type marks a raw C declaration,
    /// such as a borrowed closure's environment, already written into the name.
    fn temp_decl(&mut self, name: &str, t: &Ty) -> String {
        if t.is_poison() {
            return format!("{};", name);
        }
        let ct = self.c_type(t);
        if let Some(field) = name.strip_prefix("F->") {
            self.frame_field(&ct, field);
            return format!("{} = ({}){{0}};", name, ct);
        }
        format!("{} {} = {{0}};", ct, name)
    }

    fn add_temp(&mut self, t: &Ty, drop: bool) -> String {
        let name = self.fresh_name("t");
        let name = self.lname(&name);
        self.temps.last_mut().expect("temps outside a statement").push((name.clone(), t.clone(), drop));
        name
    }

    fn local(&self, id: usize) -> &'a ir::Local {
        &self.f.unwrap().locals[id]
    }

    fn local_ref(&self, id: usize) -> String {
        let l = self.local(id);
        match l.kind {
            LocalKind::Capture(true) => return format!("(*_env->{})", l.c_name),
            LocalKind::Capture(false) => return format!("_env->{}", l.c_name),
            _ => {}
        }
        if self.async_mode {
            return if l.by_ref { format!("(*F->{})", l.c_name) } else { format!("F->{}", l.c_name) };
        }
        if l.by_ref {
            format!("(*{})", l.c_name)
        } else {
            l.c_name.clone()
        }
    }

    fn loc(&self, span: Span) -> String {
        let (l, c) = self.src.line_col(span.lo);
        let f = self.src.file_index(span.lo);
        if self.opts.dev {
            // From the function's first line, when it is in the same file (`dev_lines`).
            if let Some(func) = self.f {
                if let Some(first) = self.dev_first_line(func) {
                    if first / 1000000 == f {
                        return format!("uni_lb_{} + {}, {}", func.c_name, (f * 1000000 + l) as i64 - first as i64, c);
                    }
                }
            }
        }
        if self.opts.mark_places {
            return format!("{}{}, {}{}", PLACE_START, f * 1000000 + l, c, PLACE_END);
        }
        format!("{}, {}", f * 1000000 + l, c)
    }

    fn debug(&self) -> bool {
        !self.opts.release
    }

    /// The variables a release build's `for` loop over `var` may test the bounds of once,
    /// before the loop (`in_range`): a list, array, slice or text in a variable the body
    /// indexes by `var`, which nothing the loop runs can make longer or shorter. A `const` one
    /// cannot change; a `var` one qualifies when the body uses it only to index it and to read
    /// its length. Neither may have its address taken, or a `var` one be borrowed by a closure,
    /// anywhere in the function. The loop's variable cannot change either.
    fn in_range_bases(&self, var: usize, kind: IntKind, body: &ir::Block) -> Vec<ir::Expr> {
        let Some(f) = self.f else { return vec![] };
        if !self.opts.release || kind != IntKind::I64 || self.local(var).mutable {
            return vec![];
        }
        let mut bases: Vec<ir::Expr> = vec![];
        ir::walk_block(body, &mut |e| {
            if let K::Index(b, i) = &e.kind {
                if let (K::Local(x), K::Local(v)) = (&b.kind, &i.kind) {
                    if *v == var && matches!(b.ty, Ty::List(_) | Ty::Array(..) | Ty::Slice(_) | Ty::Str | Ty::String) && !bases.iter().any(|y| matches!(y.kind, K::Local(z) if z == *x)) {
                        bases.push((**b).clone());
                    }
                }
            }
        });
        let is = |e: &ir::Expr, x: usize| matches!(e.kind, K::Local(y) if y == x);
        let start = self.local(var).decl.lo;
        bases.retain(|b| {
            let K::Local(x) = b.kind else { return false };
            let local = self.local(x);
            // Only what is there before the loop: the test is worked out at its head. A variable
            // of the body, such as an inner loop's element (`for row in rows { row[j] }`), is not
            // yet declared there, and is a different value on each pass besides.
            if local.decl.lo > start {
                return false;
            }
            // A view into a `shared mut` object or a locked value is left to its own checks.
            if matches!(local.kind, LocalKind::Capture(_)) || local.sources.iter().any(|s| matches!(s, ir::ViewSource::SharedMut | ir::ViewSource::Locked)) || self.uses_checked_view(b) {
                return false;
            }
            // Anywhere in the function: an address taken, or a closure that borrows it.
            let mut escapes = false;
            ir::walk_block(&f.body, &mut |e| match &e.kind {
                K::AddrOf(_) => {
                    ir::walk_expr(e, &mut |y| escapes |= is(y, x));
                }
                K::Closure(c) if local.mutable => escapes |= c.captures.iter().any(|y| is(y, x)),
                _ => {}
            });
            if escapes {
                return false;
            }
            if !local.mutable {
                return true;
            }
            // In the loop: every use indexes it or reads its length.
            let (mut uses, mut reads) = (0, 0);
            ir::walk_block(body, &mut |e| match &e.kind {
                K::Local(y) if *y == x => uses += 1,
                K::Index(b, _) | K::Len(b) if is(b, x) => reads += 1,
                _ => {}
            });
            uses == reads
        });
        bases
    }

    fn block(&mut self, b: &ir::Block, loop_body: bool) {
        let drops = self.pending_drop.take().into_iter().collect();
        self.scopes.push(Scope { drops, loop_body, temp_depth: self.temps.len() });
        if loop_body {
            let label = self.next_continue.take();
            self.continues.push(label);
        }
        for s in &b.stmts {
            self.stmt(s);
        }
        if loop_body {
            self.continues.pop();
        }
        let scope = self.scopes.pop().unwrap();
        if !always_returns(b) {
            for (n, t) in scope.drops.iter().rev() {
                let d = self.exit_stmt(n, t);
                if !d.is_empty() {
                    self.line(&d);
                }
            }
        }
    }

    /// The C for an expression in the head of an `if`, loop or `match`, or for the task an
    /// `await` waits for: a mutex it locks is released as soon as the expression has its value.
    fn lock_scope(&mut self, e: &ir::Expr, code: String) -> String {
        if !expr_locks(e) {
            return code;
        }
        format!("({{ int _mk __attribute__((cleanup(uni_unlock_cleanup))) = uni_lock_mark(); {}; }})", code)
    }

    /// What leaving a scope does for one entry: drop a value, or run a `defer`.
    fn exit_stmt(&mut self, n: &str, t: &Ty) -> String {
        if *t == Ty::Never {
            return n.to_string();
        }
        self.drop_stmt(t, &format!("&{}", n))
    }

    /// An expression as a statement of its own, with its own temporaries.
    fn standalone(&mut self, e: &ir::Expr) -> String {
        self.temps.push(vec![]);
        let v = self.expr(e);
        let temps = self.temps.pop().unwrap();
        let mut code = String::from("{ ");
        for (n, t, _) in &temps {
            code.push_str(&self.temp_decl(n, t));
            code.push(' ');
        }
        if self.owned(&e.ty) {
            let ct = self.c_type(&e.ty);
            let r = self.fresh_name("r");
            let d = self.drop_stmt(&e.ty, &format!("&{}", r));
            code.push_str(&format!("{} {} = {}; {} ", ct, r, v, d));
        } else {
            code.push_str(&format!("(void)({}); ", v));
        }
        for (n, t, d) in temps.iter().rev() {
            if *d {
                code.push_str(&self.drop_stmt(t, &format!("&{}", n)));
                code.push(' ');
            }
        }
        code.push('}');
        code
    }

    fn cleanup(&mut self, kind: Exit) -> Vec<String> {
        let (tmin, smin) = match kind {
            Exit::Return => (0, 0),
            Exit::Loop => {
                let i = self.scopes.iter().rposition(|s| s.loop_body).unwrap_or(0);
                (self.scopes[i].temp_depth, i)
            }
        };
        let mut items: Vec<(String, Ty)> = vec![];
        for level in (tmin..self.temps.len()).rev() {
            for (n, t, d) in self.temps[level].iter().rev() {
                if *d {
                    items.push((n.clone(), t.clone()));
                }
            }
        }
        for si in (smin..self.scopes.len()).rev() {
            for (n, t) in self.scopes[si].drops.iter().rev() {
                items.push((n.clone(), t.clone()));
            }
        }
        let mut out = vec![];
        for (n, t) in items {
            let d = self.exit_stmt(&n, &t);
            if !d.is_empty() {
                out.push(d);
            }
        }
        self.share_cleanup(out)
    }

    /// In an async function every variable lives in the frame, so the drops at an exit can
    /// move into a helper that takes the frame. The list at one exit ends with the list of an
    /// earlier one (variables are dropped newest first), so each helper drops what is new and
    /// calls the helper before it.
    fn share_cleanup(&mut self, stmts: Vec<String>) -> Vec<String> {
        fn frame_drop(s: &str) -> bool {
            let ident = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
            match s.strip_suffix(");").and_then(|r| r.split_once("(&F->")) {
                Some((f, field)) => ident(f) && ident(field),
                None => false,
            }
        }
        if !self.async_mode {
            return stmts;
        }
        let start = stmts.iter().rposition(|s| !frame_drop(s)).map(|i| i + 1).unwrap_or(0);
        let tail = &stmts[start..];
        if tail.len() < 4 {
            return stmts;
        }
        let name = match self.shared_cleanups.iter().find(|(l, _)| l.as_slice() == tail) {
            Some((_, n)) => n.clone(),
            None => {
                let f = self.f.unwrap();
                let name = format!("uni_clean{}_{}", self.shared_cleanups.len(), f.c_name);
                // The longest earlier list this one ends with.
                let base = self.shared_cleanups.iter().filter(|(l, _)| l.len() < tail.len() && tail.ends_with(l)).max_by_key(|(l, _)| l.len()).cloned();
                let (own, call) = match &base {
                    Some((l, n)) => (&tail[..tail.len() - l.len()], format!(" {}(F);", n)),
                    None => (tail, String::new()),
                };
                self.shared_cleanup_code.push_str(&format!("static void {}(struct uni_frame_{} *F) {{ {}{} }}\n", name, f.c_name, own.join(" "), call));
                self.shared_cleanups.push((tail.to_vec(), name.clone()));
                name
            }
        };
        let mut out = stmts[..start].to_vec();
        out.push(format!("{}(F);", name));
        out
    }

    /// Joins generated lines so they can sit inside a statement expression. With `-g` the
    /// `#line` of each statement inside stays on a line of its own, and the line of the
    /// statement around them is given again after them.
    fn one_line(&self, code: &str) -> String {
        let mut out = String::new();
        let mut marked = false;
        for l in code.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            if l.starts_with("#line ") {
                out.push('\n');
                out.push_str(l);
                out.push('\n');
                marked = true;
            } else {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(l);
            }
        }
        if let (true, Some(d)) = (marked, &self.cur_line) {
            out.push('\n');
            out.push_str(d);
        }
        out
    }

    /// `#line` for a statement, in builds for a debugger.
    fn line_directive(&mut self, s: &Stmt) {
        if !self.opts.lines || self.f.is_none() {
            return;
        }
        let span = match s {
            Stmt::Let { init: e, .. } | Stmt::LetTuple { init: e, .. } | Stmt::Discard(e) | Stmt::Expr(e) | Stmt::Assert(e, _) | Stmt::Return(Some(e)) | Stmt::Defer(e) => e.span,
            Stmt::Assign { place, .. } => place.span,
            Stmt::If { cond: ir::Cond::Bool(e), .. } | Stmt::If { cond: ir::Cond::Some { opt: e, .. }, .. } | Stmt::While { cond: e, .. } => e.span,
            Stmt::ForRange { lo, .. } => lo.span,
            Stmt::ForEach { seq, .. } | Stmt::ForSource { seq, .. } => seq.span,
            Stmt::Match(m) => m.scrut.span,
            Stmt::Await { task, .. } => task.span,
            _ => return,
        };
        if span == Span::default() {
            return;
        }
        let f = self.src.file_index(span.lo);
        let (line, _) = self.src.line_col(span.lo);
        if self.line_files.len() <= f {
            // Full paths, so the debugger finds the files wherever it is started. The standard
            // library lives inside the compiler: a copy is written out for the debugger to show.
            let src = self.src;
            self.line_files = src
                .files
                .iter()
                .map(|x| match x.path.strip_prefix("<std>/") {
                    Some(name) => std_copy(name, &src.text[x.base..x.base + x.len]).unwrap_or(x.path.clone()),
                    None => std::path::Path::new(&x.path).canonicalize().map(|p| p.display().to_string()).unwrap_or(x.path.clone()),
                })
                .collect();
        }
        self.cur_line = Some(format!("#line {} {}\n", line, c_string(self.line_files[f].as_bytes())));
    }

    fn stmt(&mut self, s: &Stmt) {
        let outer = self.cur_line.clone();
        let (use_checks, ran) = (self.use_checks, self.ran);
        self.line_directive(s);
        self.stmt_inner(s);
        self.cur_line = outer;
        self.use_checks = use_checks;
        self.ran |= ran;
    }

    fn stmt_inner(&mut self, s: &Stmt) {
        self.view_checks(s);
        self.temps.push(vec![]);
        let saved = std::mem::take(&mut self.out);
        // A mutex locked in this statement is released when it ends, or at any exit from it.
        let simple = matches!(s, Stmt::Let { .. } | Stmt::LetTuple { .. } | Stmt::Discard(_) | Stmt::Expr(_) | Stmt::Assign { .. } | Stmt::Return(_) | Stmt::Assert(..));
        let mark = if simple && stmt_locks(s) {
            let mk = self.fresh_name("mk");
            self.line(&format!("int {} = uni_lock_mark();", mk));
            let code = format!("uni_unlock_to({});", mk);
            self.scopes.last_mut().unwrap().drops.push((code.clone(), Ty::Never));
            Some(code)
        } else {
            None
        };
        self.gen_stmt(s);
        if let Some(code) = mark {
            let drops = &mut self.scopes.last_mut().unwrap().drops;
            if let Some(i) = drops.iter().rposition(|(c, t)| *t == Ty::Never && *c == code) {
                drops.remove(i);
            }
            self.line(&code);
        }
        let code = std::mem::replace(&mut self.out, saved);
        let temps = self.temps.pop().unwrap();
        for (name, ty, _) in &temps {
            let d = self.temp_decl(name, ty);
            self.line(&d);
        }
        self.out.push_str(&code);
        let extend = matches!(s, Stmt::Let { .. } | Stmt::LetTuple { .. });
        for (name, ty, drop) in temps.iter().rev() {
            if !drop {
                continue;
            }
            if extend {
                self.scopes.last_mut().unwrap().drops.push((name.clone(), ty.clone()));
            } else {
                let d = self.drop_stmt(ty, &format!("&{}", name));
                if !d.is_empty() {
                    self.line(&d);
                }
            }
        }
    }

    fn gen_stmt(&mut self, s: &Stmt) {
        if matches!(s, Stmt::While { .. } | Stmt::ForRange { .. } | Stmt::ForEach { .. } | Stmt::ForSource { .. }) {
            // A loop's body runs again after any part of it, so a view made in the loop, and
            // the loop's own check, are in force for the whole loop: its region.
            let r = self.open_region();
            self.view_regions.push(r);
            self.gen_stmt_inner(s);
            self.view_regions.pop();
            self.close_region(r);
            return;
        }
        self.gen_stmt_inner(s);
    }

    fn gen_stmt_inner(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { local, init } => {
                let l = self.local(*local);
                if l.ty == Ty::Never || l.ty == Ty::Void || l.ty.is_poison() {
                    let v = self.expr(init);
                    self.line(&format!("{};", v));
                    return;
                }
                let ct = self.c_type(&l.ty);
                // `mut name = place`: a pointer to the place.
                if l.by_ref {
                    let v = self.lvalue(init);
                    let d = self.decl(&format!("{} *", ct), &l.c_name, &format!("&{}", v));
                    self.line(&d);
                    self.guard_local(*local, init, &[], false);
                    return;
                }
                // A tuple of views, such as an `enumerate` step's `(i, element)`, is built in
                // place: it owns nothing, so it is not a temporary to drop.
                let v = if l.kind == LocalKind::View && !matches!(init.kind, K::Tuple(_)) { self.borrow(init) } else { self.expr(init) };
                let d = self.decl(&ct, &l.c_name, &v);
                self.line(&d);
                if l.kind == LocalKind::Owning && self.owned(&l.ty) {
                    let n = self.lname(&l.c_name);
                    self.scopes.last_mut().unwrap().drops.push((n, l.ty.clone()));
                }
                self.guard_local(*local, init, &[], false);
            }
            Stmt::LetTuple { locals, init, owning } => {
                let ct = self.c_type(&init.ty);
                let v = if *owning { self.expr(init) } else { self.borrow(init) };
                let t = self.fresh_name("tup");
                let d = self.decl(&ct, &t, &v);
                self.line(&d);
                let t = self.lname(&t);
                let elems = match &init.ty {
                    Ty::Tuple(ts) => ts.clone(),
                    _ => vec![],
                };
                for (i, l) in locals.iter().enumerate() {
                    match l {
                        Some(id) => {
                            let l = self.local(*id);
                            let lt = self.c_type(&l.ty);
                            let d = self.decl(&lt, &l.c_name, &format!("{}.f{}", t, i));
                            self.line(&d);
                            if *owning && l.kind == LocalKind::Owning && self.owned(&l.ty) {
                                let n = self.lname(&l.c_name);
                                self.scopes.last_mut().unwrap().drops.push((n, l.ty.clone()));
                            }
                        }
                        None => {
                            if *owning {
                                if let Some(et) = elems.get(i) {
                                    let d = self.drop_stmt(et, &format!("&{}.f{}", t, i));
                                    if !d.is_empty() {
                                        self.line(&d);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Stmt::Discard(e) | Stmt::Expr(e) => {
                if matches!(e.ty, Ty::Void | Ty::Never) {
                    let v = self.expr(e);
                    self.line(&format!("{};", v));
                } else {
                    let v = self.borrow(e);
                    self.line(&format!("(void)({});", v));
                }
            }
            Stmt::Assign { place, op, value, span } => self.assign(place, *op, value, *span),
            Stmt::If { cond, then, els } => self.if_stmt(cond, then, els.as_ref()),
            Stmt::While { cond, body } => {
                self.temps.push(vec![]);
                let saved = std::mem::take(&mut self.out);
                let c = self.expr(cond);
                let c = self.lock_scope(cond, c);
                let pre = std::mem::replace(&mut self.out, saved);
                let ctemps = self.temps.pop().unwrap();
                if ctemps.is_empty() && pre.is_empty() {
                    self.line(&format!("while ({}) {{", c));
                    self.ind += 1;
                    self.block(body, true);
                    self.ind -= 1;
                    self.line("}");
                } else {
                    self.line("for (;;) {");
                    self.ind += 1;
                    for (n, t, _) in &ctemps {
                        let d = self.temp_decl(n, t);
                        self.line(&d);
                    }
                    let b = self.fresh_name("c");
                    self.line(&format!("bool {} = {};", b, c));
                    for (n, t, d) in ctemps.iter().rev() {
                        if *d {
                            let ds = self.drop_stmt(t, &format!("&{}", n));
                            self.line(&ds);
                        }
                    }
                    self.line(&format!("if (!{}) break;", b));
                    self.block(body, true);
                    self.ind -= 1;
                    self.line("}");
                }
            }
            Stmt::ForRange { var, kind, lo, hi, inclusive, step, body, span } => {
                let ct = kind.c_name();
                let v = match var {
                    Some(id) => self.local(*id).c_name.clone(),
                    None => self.fresh_name("i"),
                };
                let l = self.expr(lo);
                let l = self.lock_scope(lo, l);
                let h = self.expr(hi);
                let h = self.lock_scope(hi, h);
                let end = self.fresh_name("end");
                let step_v = match step {
                    Some(s) => {
                        let sv = self.expr(s);
                        let sv = self.lock_scope(s, sv);
                        Some(if self.debug() { format!("({})uni_check_step((int64_t)({}), {})", ct, sv, self.loc(*span)) } else { sv })
                    }
                    None => None,
                };
                // An inclusive range or a step could carry the variable past the type's largest
                // value on the last pass, so such a loop ends its body by leaving when there is
                // no next pass, before the step: `lo..=255` of `u8` ends, and
                // `(0..255).step(10)` does not wrap around. `continue` jumps to that test.
                let ut = if ct.starts_with('u') { ct.to_string() } else { format!("u{}", ct) };
                let st = self.fresh_name("step");
                let (d, v, end, st) = if self.async_mode {
                    // The loop's state lives in the frame, so the loop resumes after an `await`.
                    for n in [&v, &end, &st] {
                        self.frame_field(ct, n);
                    }
                    (String::new(), self.lname(&v), self.lname(&end), self.lname(&st))
                } else {
                    (format!("{} ", ct), v, end, st)
                };
                let cmp = if *inclusive { "<=" } else { "<" };
                let max = format!("{}_MAX", ct.trim_end_matches("_t").to_uppercase());
                // Each variable the body indexes by the loop's variable, whose length the loop
                // cannot change, gets a test worked out once, before the first pass: whether
                // every value of the variable is in bounds. Its index checks test that first.
                // It does not change in the loop, so the C compiler makes a copy of the loop
                // without them for when it holds, and the checks cost nothing there; when it
                // does not, they stop the program exactly where they would have.
                let mut guards = String::new();
                let mut in_range = vec![];
                if let (Some(var), false) = (var, self.async_mode) {
                    for base in self.in_range_bases(*var, *kind, body) {
                        let K::Local(id) = base.kind else { continue };
                        let len = match &base.ty {
                            Ty::Array(_, n) => format!("INT64_C({})", n),
                            _ => format!("{}.len", self.borrow(&base)),
                        };
                        // The last index is below `end`, or `end` itself when inclusive.
                        let below = if *inclusive { "<" } else { "<=" };
                        let g = self.fresh_name("inr");
                        guards.push_str(&format!(", {g} = ({v} >= 0 && {end} {below} {len})"));
                        in_range.push((id, *var, g));
                    }
                }
                let (head, last) = match &step_v {
                    // `for (i = a; i < b; i++)`, exactly as C (section 17).
                    None if !*inclusive => (format!("for ({d}{v} = {l}, {end} = {h}{guards}; {v} < {end}; {v}++) {{"), None),
                    // Only an end at the largest value can wrap; the test of that does not change
                    // in the loop, so the C compiler makes a copy of the loop without it.
                    None => (format!("for ({d}{v} = {l}, {end} = {h}{guards}; {v} <= {end}; {v}++) {{"), Some(format!("{end} == {max} && {v} == {end}"))),
                    // No next pass when the distance left, counted without overflow, is less
                    // than the step (or no more than it, for an exclusive range).
                    Some(sv) => {
                        let none = if *inclusive { "<" } else { "<=" };
                        (format!("for ({d}{v} = {l}, {end} = {h}, {st} = {sv}{guards}; {v} {cmp} {end}; {v} += {st}) {{"), Some(format!("{end} > {max} - {st} && ({ut}){end} - ({ut}){v} {none} ({ut}){st}")))
                    }
                };
                self.line(&head);
                let label = last.as_ref().map(|_| self.fresh_name("next"));
                self.next_continue = label.clone();
                self.ind += 1;
                let depth = self.in_range.len();
                self.in_range.extend(in_range);
                self.block(body, true);
                self.in_range.truncate(depth);
                if let (Some(label), Some(last)) = (label, last) {
                    self.line(&format!("{}: if ({}) break;", label, last));
                }
                self.ind -= 1;
                self.line("}");
            }
            Stmt::ForEach { index, elem, by_ref, seq, body } => {
                let st = self.c_type(&seq.ty);
                let s0 = self.fresh_name("seq");
                let i0 = self.fresh_name("i");
                if self.async_mode {
                    self.frame_field(&if *by_ref { format!("{} *", st) } else { st.clone() }, &s0);
                    self.frame_field("int64_t", &i0);
                }
                let s = self.lname(&s0);
                let i = self.lname(&i0);
                let (len, ptr) = match &seq.ty {
                    Ty::Array(_, n) => (n.to_string(), if *by_ref { format!("{}->a", s) } else { format!("{}.a", s) }),
                    _ => {
                        if *by_ref {
                            (format!("{}->len", s), format!("{}->ptr", s))
                        } else {
                            (format!("{}.len", s), format!("{}.ptr", s))
                        }
                    }
                };
                // The guard is made once the sequence is worked out, which may keep its
                // handle in a variable.
                let going;
                if self.async_mode {
                    let v = if *by_ref { format!("&{}", self.lvalue(seq)) } else { self.borrow(seq) };
                    let v = self.lock_scope(seq, v);
                    self.line(&format!("{{ {} = {};", s, v));
                    self.ind += 1;
                    going = self.loop_guard(seq);
                    self.line(&format!("for ({} = 0; {} < {}; {}++) {{", i, i, len, i));
                } else {
                    if *by_ref {
                        let v = format!("&{}", self.lvalue(seq));
                        let v = self.lock_scope(seq, v);
                        self.line(&format!("{{ {} *{} = {};", st, s, v));
                    } else {
                        let v = self.borrow(seq);
                        let v = self.lock_scope(seq, v);
                        self.line(&format!("{{ {} {} = {};", st, s, v));
                    }
                    self.ind += 1;
                    going = self.loop_guard(seq);
                    self.line(&format!("for (int64_t {} = 0; {} < {}; {}++) {{", i, i, len, i));
                }
                self.ind += 1;
                if let Some(ix) = index {
                    let n = self.local(*ix).c_name.clone();
                    let d = self.decl("int64_t", &n, &i);
                    self.line(&d);
                }
                if let Some(check) = &going {
                    self.line(check);
                }
                if let Some(el) = elem {
                    let l = self.local(*el);
                    let et = self.c_type(&l.ty);
                    if *by_ref {
                        let d = self.decl(&format!("{} *", et), &l.c_name, &format!("&{}[{}]", ptr, i));
                        self.line(&d);
                    } else {
                        let d = self.decl(&et, &l.c_name, &format!("{}[{}]", ptr, i));
                        self.line(&d);
                    }
                    self.guard_local(*el, seq, &[], true);
                }
                self.block(body, true);
                self.ind -= 1;
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
            Stmt::Match(m) => self.match_code(m, None),
            Stmt::Defer(e) => {
                // Written out again at every exit of the block, after the values declared since.
                // The views it uses into `shared mut` objects are checked then, and where they
                // are used once it has run code.
                let mut used: Vec<usize> = vec![];
                ir::walk_expr(e, &mut |x| {
                    if let K::Local(id) = x.kind {
                        if !used.contains(&id) {
                            used.push(id);
                        }
                    }
                });
                let mut checks = String::new();
                for id in used {
                    checks.push_str(&self.local_checks(id, e.span));
                }
                self.use_checks = !checks.is_empty();
                self.ran = false;
                let mut code = self.standalone(e);
                // A mutex it locks is released when it has run, as at the end of a statement.
                if expr_locks(e) {
                    let mk = self.fresh_name("mk");
                    code = format!("{{ int {} = uni_lock_mark(); {} uni_unlock_to({}); }}", mk, code, mk);
                }
                let code = if checks.is_empty() { code } else { format!("{{ {}{} }}", checks, code) };
                self.scopes.last_mut().unwrap().drops.push((code, Ty::Never));
            }
            Stmt::Block(b) => {
                self.line("{");
                self.ind += 1;
                self.block(b, false);
                self.ind -= 1;
                self.line("}");
            }
            Stmt::ForSource { source, first, second, seq, body } => {
                let sl = self.source_loop(source, seq, true);
                self.line("{");
                self.ind += 1;
                for l in &sl.setup {
                    self.line(l);
                }
                let going = self.loop_guard(seq);
                self.line(&format!("{} {{", sl.head));
                self.ind += 1;
                if let Some(check) = &going {
                    self.line(check);
                }
                if !sl.fetch.is_empty() {
                    self.line(&sl.fetch);
                }
                for (local, v) in [(first, Some(sl.elem.clone())), (second, sl.second.clone())] {
                    if let (Some(id), Some(v)) = (local, v) {
                        let l = self.local(*id);
                        let lt = self.c_type(&l.ty);
                        let d = self.decl(&lt, &l.c_name, &v);
                        self.line(&d);
                        self.guard_local(*id, seq, &[], true);
                    }
                }
                self.block(body, true);
                self.ind -= 1;
                self.line("}");
                self.ind -= 1;
                self.line("}");
            }
            Stmt::Await { dest, task, .. } => self.await_stmt(*dest, task),
            Stmt::Return(e) if self.async_mode => {
                let mut code = vec![];
                if let Some(e) = e {
                    let v = self.expr(e);
                    if e.ty == Ty::Void {
                        code.push(format!("{};", v));
                    } else {
                        code.push(format!("F->result = {};", v));
                    }
                }
                code.extend(self.cleanup(Exit::Return));
                code.push("return 1;".into());
                self.line(&format!("{{ {} }}", code.join(" ")));
            }
            Stmt::Return(e) => {
                let f = self.f.unwrap();
                let ret = f.ret.clone();
                match e {
                    Some(e) if f.ret_ref => {
                        let rt = self.c_type(&ret);
                        let lv = self.lvalue(e);
                        let r = self.fresh_name("ret");
                        let mut code = vec![format!("{} *{} = &{};", rt, r, lv)];
                        code.extend(self.cleanup(Exit::Return));
                        code.push(format!("return {};", r));
                        self.line(&format!("{{ {} }}", code.join(" ")));
                    }
                    Some(e) if ret != Ty::Void => {
                        let rt = self.c_type(&ret);
                        let v = self.expr(e);
                        let r = self.fresh_name("ret");
                        let mut code = vec![format!("{} {} = {};", rt, r, v)];
                        code.extend(self.cleanup(Exit::Return));
                        code.push(format!("return {};", r));
                        self.line(&format!("{{ {} }}", code.join(" ")));
                    }
                    Some(e) => {
                        let v = self.expr(e);
                        let mut code = vec![format!("{};", v)];
                        code.extend(self.cleanup(Exit::Return));
                        code.push("return;".into());
                        self.line(&format!("{{ {} }}", code.join(" ")));
                    }
                    None => {
                        let mut code = self.cleanup(Exit::Return);
                        if ret == Ty::Void {
                            code.push("return;".into());
                        } else {
                            let rt = self.c_type(&ret);
                            code.push(format!("return ({}){{0}};", rt));
                        }
                        self.line(&format!("{{ {} }}", code.join(" ")));
                    }
                }
            }
            Stmt::Break | Stmt::Continue => {
                let mut code = self.cleanup(Exit::Loop);
                code.push(match (s, self.continues.last()) {
                    (Stmt::Break, _) => "break;".into(),
                    (_, Some(Some(label))) => format!("goto {};", label),
                    _ => "continue;".into(),
                });
                self.line(&format!("{{ {} }}", code.join(" ")));
            }
            Stmt::Assert(c, span) => {
                if self.debug() || self.opts.test {
                    self.assert_part(c, c, *span);
                }
            }
        }
    }

    /// The check of `c`, all of what an `assert` at `span` says (`whole`) or a part of its `&&`s:
    /// each part is a check of its own, so that a failure names the one that was false, and that
    /// of a comparison shows its two sides, which are worked out once, in order, as ever.
    fn assert_part(&mut self, c: &ir::Expr, whole: &ir::Expr, span: Span) {
        if let K::Binary(BinOp::And, a, b) = &c.kind {
            self.assert_part(a, whole, span);
            self.assert_part(b, whole, span);
            return;
        }
        let quoted = |g: &Self, e: &ir::Expr| c_string(g.src.slice(e.span).as_bytes());
        let part = if c.span == whole.span { "NULL".to_string() } else { quoted(self, c) };
        let said = format!("{}, {}, {}", self.loc(span), quoted(self, whole), part);
        let v = match &c.kind {
            K::Binary(op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), a, b) if !matches!(a.ty, Ty::Void | Ty::Never) && !matches!(b.ty, Ty::Void | Ty::Never) => {
                let op = *op;
                self.in_order(&[a, b], &c.ty, c.span, |g| {
                    let (pre, v) = g.operands(&[(a, Pass::Borrow), (b, Pass::Borrow)]);
                    let (l, r) = (g.fresh_name("l"), g.fresh_name("r"));
                    let (lt, rt) = (g.c_type(&a.ty), g.c_type(&b.ty));
                    let holds = g.compare(op, &a.ty, &l, &r);
                    let shown = g.assert_fn(&a.ty, &b.ty);
                    format!("({{ {}{} {} = {}; {} {} = {}; if (__builtin_expect(!{}, 0)) {}({}, {}, {}, {}); true; }})", pre, lt, l, v[0], rt, r, v[1], holds, shown, said, op == BinOp::Ne, l, r)
                })
            }
            _ => self.expr(c),
        };
        self.line(&format!("if (!({})) uni_assert_failed({}, NULL, NULL);", v, said));
    }

    /// The function that ends a failed comparison of an `a` and a `b`, saying what each was.
    fn assert_fn(&mut self, a: &Ty, b: &Ty) -> String {
        let name = format!("uni_assert_{}_{}", self.mangle(a), self.mangle(b));
        let (at, bt) = (self.c_type(a), self.c_type(b));
        let (a, b) = (a.clone(), b.clone());
        let proto = format!("static void {}(int line, int col, const char *text, const char *part, bool same, {} l, {} r)", name, at, bt);
        self.helper(&name, proto, move |g| {
            let (l, r) = (g.fmt_stmt(&a, "&o", "l", "true"), g.fmt_stmt(&b, "&o", "r", "true"));
            format!(
                "    uni_String ls = {{0}}, rs = {{0}};\n    uni_out o = uni_out_string(&ls);\n    {}\n    if (!same) {{\n        o = uni_out_string(&rs);\n        {}\n    }}\n    uni_assert_failed(line, col, text, part, &ls, same ? NULL : &rs);\n",
                l, r
            )
        })
    }

    fn simple_place(e: &ir::Expr) -> bool {
        match &e.kind {
            K::Local(_) => true,
            K::Field(b, _) | K::TupleField(b, _) => Self::simple_place(b),
            _ => false,
        }
    }

    fn assign(&mut self, place: &ir::Expr, op: Option<BinOp>, value: &ir::Expr, span: Span) {
        // A value that may run code is worked out before the place, which it may change: the
        // place is then worked out, and the views it is reached through checked, as they are
        // after it. (C leaves the order of the two sides open.)
        // `map[key] = value` too: its key is part of the place.
        let reorder = !is_simple(value) && !matches!(place.kind, K::Local(id) if !self.local(id).by_ref);
        if reorder {
            // A view takes no value; memory behind a pointer takes the value, which moves there.
            let target_view = op.is_none() && crate::check::place_root(place).map(|r| self.local(r).kind == LocalKind::View && !(self.local(r).by_ref && self.local(r).mutable)).unwrap_or(false);
            let v = if target_view { self.borrow(value) } else { self.expr(value) };
            let ct = self.c_type(&value.ty);
            // An owned value made before a place that may leave the statement (`?`) is held
            // in a statement temporary, which that exit drops; the assignment takes it out.
            let held = !target_view && self.owned(&value.ty) && may_leave(place);
            let t = if held {
                let t = self.add_temp(&value.ty, true);
                self.line(&format!("{{ {} = {};", t, v));
                t
            } else {
                let t = self.fresh_name("v");
                self.line(&format!("{{ {} {} = {};", ct, t, v));
                t
            };
            let mut ids = vec![];
            ir::walk_expr(place, &mut |e| {
                if let K::Local(id) = e.kind {
                    ids.push(id);
                }
            });
            ids.dedup();
            let use_checks = std::mem::replace(&mut self.use_checks, false);
            for id in ids {
                let checks = self.local_checks(id, span);
                if !checks.is_empty() {
                    self.line(checks.trim_end());
                }
            }
            let hoisted = ir::Expr { kind: K::Hoisted(t.clone(), false, false), ty: value.ty.clone(), span: value.span };
            self.assign_ordered(place, op, &hoisted, span);
            if held {
                // The place has it now: the temporary is left empty, so dropping it does nothing.
                self.line(&format!("{} = ({}){{0}};", t, ct));
            }
            self.use_checks = use_checks;
            self.line("}");
            return;
        }
        self.assign_ordered(place, op, value, span);
    }

    fn assign_ordered(&mut self, place: &ir::Expr, op: Option<BinOp>, value: &ir::Expr, span: Span) {
        let late = computed_handle(place);
        if !late {
            if let Some(bump) = self.shared_bump(place, span) {
                self.line(&format!("{};", bump));
            }
        }
        self.assign_inner(place, op, value, span);
        // A handle worked out by a call or an index is known once the place is: the change
        // is counted, and checked against what calls hold, as soon as it is made.
        if late {
            if let Some(bump) = self.shared_bump(place, span) {
                self.line(&format!("{};", bump));
            }
        }
        // A `var` view was pointed somewhere else: so is what it depends on.
        if let K::Local(id) = place.kind {
            if let Some(g) = self.origins.get(&id).cloned().filter(|o| o.dynamic) {
                let to = self.shared_origin(value);
                self.point_guard(&g, to, value.span);
            }
        }
    }

    fn assign_inner(&mut self, place: &ir::Expr, op: Option<BinOp>, value: &ir::Expr, span: Span) {
        if let (None, K::Index(m, k)) = (op, &place.kind) {
            if let Ty::Map(..) = &m.ty {
                // `map[key] = value` inserts the key if it is missing.
                let f = self.map_helper(&m.ty.clone(), "put");
                let mv = self.lvalue(m);
                let kt = self.c_type(&k.ty);
                let kv = self.borrow(k);
                let vt = self.c_type(&value.ty);
                let v = self.expr(value);
                let (a, b) = (self.fresh_name("k"), self.fresh_name("v"));
                self.line(&format!("{{ {} {} = {}; {} {} = {}; {}(&{}, {}, {}); }}", kt, a, kv, vt, b, v, f, mv, a, b));
                return;
            }
        }
        let ty = place.ty.clone();
        let ct = self.c_type(&ty);
        let saved = self.string_write;
        self.string_write = string_byte(place);
        self.assign_place(place, op, value, span, &ty, &ct);
        self.string_write = saved;
    }

    fn assign_place(&mut self, place: &ir::Expr, op: Option<BinOp>, value: &ir::Expr, span: Span, ty: &Ty, ct: &str) {
        let (ty, ct) = (ty.clone(), ct.to_string());
        match op {
            None => {
                let target_view = crate::check::place_root(place).map(|r| self.local(r).kind == LocalKind::View && !(self.local(r).by_ref && self.local(r).mutable)).unwrap_or(false);
                // Memory behind a raw pointer may not hold a value yet (`alloc` gives it
                // uninitialized), so what is there is not dropped; the new value moves in.
                let through_pointer = crate::check::through_pointer(place);
                if through_pointer && !target_view {
                    let v = self.expr(value);
                    let pl = self.place(place);
                    self.line(&format!("{} = {};", pl, v));
                } else if self.owned(&ty) && !target_view {
                    let v = self.expr(value);
                    let pl = self.place(place);
                    let a = self.fresh_name("a");
                    let p = self.fresh_name("p");
                    if self.drop_runs_code(&ty, &mut vec![]) {
                        // A `drop` of the program's may change the place it is dropped from
                        // (through a `shared mut` handle): the old value is moved out and the
                        // new one put in first, so the drop sees a whole value there, and
                        // what it does to the place acts on the new one.
                        let o = self.fresh_name("o");
                        let d = self.drop_stmt(&ty, &format!("&{}", o));
                        self.line(&format!("{{ {} {} = {}; {} *{} = &{}; {} {} = *{}; *{} = {}; {} }}", ct, a, v, ct, p, pl, ct, o, p, p, a, d));
                    } else {
                        let d = self.drop_stmt(&ty, &p);
                        self.line(&format!("{{ {} {} = {}; {} *{} = &{}; {} *{} = {}; }}", ct, a, v, ct, p, pl, d, p, a));
                    }
                } else {
                    let v = if target_view { self.borrow(value) } else { self.expr(value) };
                    let pl = self.place(place);
                    self.line(&format!("{} = {};", pl, v));
                }
            }
            Some(op) => {
                let v = self.expr(value);
                if Self::simple_place(place) {
                    let pl = self.place(place);
                    // Integer `/=` and `%=` check for zero in every build (`arith`).
                    let int_div = ty.is_int() && matches!(op, BinOp::Div | BinOp::Rem);
                    if !self.debug() && !int_div && (ty.is_float() || matches!(&ty, Ty::Int(k) if k.bits() >= 32)) && !(ty.is_float() && op == BinOp::Rem) && !matches!(op, BinOp::Shl | BinOp::Shr) {
                        self.line(&format!("{} {}= {};", pl, op.text(), v));
                    } else {
                        let r = self.arith(op, &ty, &pl, &v, span);
                        self.line(&format!("{} = {};", pl, r));
                    }
                } else {
                    let pl = self.place(place);
                    let p = self.fresh_name("p");
                    let r = self.arith(op, &ty, &format!("(*{})", p), &v, span);
                    self.line(&format!("{{ {} *{} = &{}; *{} = {}; }}", ct, p, pl, p, r));
                }
            }
        }
    }

    fn if_stmt(&mut self, cond: &ir::Cond, then: &ir::Block, els: Option<&ir::Block>) {
        match cond {
            ir::Cond::Bool(c) => {
                let code = self.expr(c);
                let c = self.lock_scope(c, code);
                self.line(&format!("if ({}) {{", c));
            }
            ir::Cond::Some { local, opt } => {
                let ot = self.c_type(&opt.ty);
                let o0 = self.fresh_name("o");
                // A binding that owns a new value takes it out of the optional.
                let owning = local.map(|id| self.local(id).kind == LocalKind::Owning && self.owned(&self.local(id).ty.clone())).unwrap_or(false);
                let v = if owning { self.expr(opt) } else { self.borrow(opt) };
                let v = self.lock_scope(opt, v);
                let o = self.lname(&o0);
                let (has, val) = self.opt_parts(&opt.ty, &o);
                let d = self.decl(&ot, &o0, &v);
                self.line(&format!("{{ {}", d));
                self.line(&format!("if ({}) {{", has));
                if let Some(id) = local {
                    let l = self.local(*id);
                    let lt = self.c_type(&l.ty);
                    self.ind += 1;
                    let d = self.decl(&lt, &l.c_name, &val);
                    self.line(&d);
                    self.guard_local(*id, opt, &[0xF_0001], false);
                    self.ind -= 1;
                    if owning {
                        self.pending_drop = Some((self.lname(&l.c_name), l.ty.clone()));
                    }
                }
            }
        }
        self.ind += 1;
        self.block(then, false);
        self.ind -= 1;
        match els {
            Some(e) => {
                self.line("} else {");
                self.ind += 1;
                self.block(e, false);
                self.ind -= 1;
                self.line("}");
            }
            None => self.line("}"),
        }
        if matches!(cond, ir::Cond::Some { .. }) {
            self.line("}");
        }
    }

    /// The "has a value" test and the value, for an optional held in `v`.
    fn opt_parts(&self, t: &Ty, v: &str) -> (String, String) {
        match t {
            Ty::Option(inner) if is_ptr_box(&inner) => (format!("({} != NULL)", v), v.to_string()),
            Ty::Option(_) => (format!("{}.has", v), format!("{}.value", v)),
            Ty::Result(_, _) => (format!("!{}.is_err", v), format!("{}.ok", v)),
            _ => ("true".into(), v.to_string()),
        }
    }

    fn match_code(&mut self, m: &ir::Match, target: Option<&str>) {
        let st = self.c_type(&m.scrut.ty);
        let s0 = self.fresh_name("m");
        let s;
        if m.by_ref {
            // Matched in place, so that `mut` bindings change the value itself.
            let v = format!("&{}", self.lvalue(&m.scrut));
            let d = self.decl(&format!("{} *", st), &s0, &v);
            self.line(&format!("{{ {}", d));
            s = format!("(*{})", self.lname(&s0));
        } else {
            let v = self.borrow(&m.scrut);
            let v = if m.chain { v } else { self.lock_scope(&m.scrut, v) };
            s = self.lname(&s0);
            let d = self.decl(&st, &s0, &v);
            self.line(&format!("{{ {}", d));
        }
        let n = m.arms.len();
        // With guards, an arm that matched may still not run, so each arm is tested in turn
        // until one runs, instead of as an `else if` chain.
        let done = if m.arms.iter().any(|a| a.guard.is_some()) {
            let d = self.fresh_name("done");
            let line = self.decl("bool", &d, "0");
            self.line(&line);
            Some(self.lname(&d))
        } else {
            None
        };
        for (i, arm) in m.arms.iter().enumerate() {
            let last = i + 1 == n;
            let conds: Vec<Option<String>> = arm.pats.iter().map(|p| self.pat_cond(p, &s, &m.scrut.ty)).collect();
            let cond = if conds.iter().any(|c| c.is_none()) {
                None
            } else {
                Some(conds.into_iter().map(|c| c.unwrap()).collect::<Vec<_>>().join(" || "))
            };
            if let Some(done) = &done {
                self.guarded_arm(arm, cond, done, &s, &m.scrut, target);
                continue;
            }
            let head = match (&cond, i == 0, last) {
                (_, true, true) => "{".to_string(),
                (Some(c), true, false) => format!("if ({}) {{", c),
                (None, true, false) => "if (1) {".to_string(),
                (_, false, true) => "} else {".to_string(),
                (Some(c), false, false) => format!("}} else if ({}) {{", c),
                (None, false, false) => "} else if (1) {".to_string(),
            };
            self.line(&head);
            self.ind += 1;
            self.scopes.push(Scope { drops: vec![], loop_body: false, temp_depth: self.temps.len() });
            let mut binds = vec![];
            if arm.pats.len() == 1 {
                self.pat_binds(&arm.pats[0], &s, &m.scrut.ty, &mut binds);
            }
            for b in binds {
                self.line(&b);
            }
            if self.debug() && arm.pats.len() == 1 {
                let mut bound = vec![];
                pat_paths(&arm.pats[0], &mut vec![], &mut bound);
                for (id, path) in bound {
                    self.guard_local(id, &m.scrut, &path, false);
                }
            }
            match &arm.body {
                ir::ArmBody::Block(b) => self.block(b, false),
                ir::ArmBody::Expr(e) => self.assign_branch(target, e),
            }
            self.scopes.pop();
            self.ind -= 1;
        }
        if n > 0 && done.is_none() {
            self.line("}");
        }
        self.line("}");
    }

    /// One arm of a `match` with guards: it runs if no arm before it ran, its patterns match
    /// and its guard holds.
    fn guarded_arm(&mut self, arm: &ir::Arm, cond: Option<String>, done: &str, s: &str, scrut: &ir::Expr, target: Option<&str>) {
        match cond {
            Some(c) => self.line(&format!("if (!{} && {}) {{", done, c)),
            None => self.line(&format!("if (!{}) {{", done)),
        }
        self.ind += 1;
        self.scopes.push(Scope { drops: vec![], loop_body: false, temp_depth: self.temps.len() });
        let mut binds = vec![];
        if arm.pats.len() == 1 {
            self.pat_binds(&arm.pats[0], s, &scrut.ty, &mut binds);
        }
        for b in binds {
            self.line(&b);
        }
        if self.debug() && arm.pats.len() == 1 {
            let mut bound = vec![];
            pat_paths(&arm.pats[0], &mut vec![], &mut bound);
            for (id, path) in bound {
                self.guard_local(id, scrut, &path, false);
            }
        }
        if let Some(g) = &arm.guard {
            let v = self.guard_value(g);
            self.line(&format!("if ({}) {{", v));
            self.ind += 1;
        }
        self.line(&format!("{} = 1;", done));
        match &arm.body {
            ir::ArmBody::Block(b) => self.block(b, false),
            ir::ArmBody::Expr(e) => self.assign_branch(target, e),
        }
        if arm.guard.is_some() {
            self.ind -= 1;
            self.line("}");
        }
        self.scopes.pop();
        self.ind -= 1;
        self.line("}");
    }

    /// A guard's value, worked out with its own temporaries, which are dropped before the arm
    /// runs. A guard that waits arrives as statements that store the value in a variable.
    fn guard_value(&mut self, g: &ir::Expr) -> String {
        // A guard that waits stores its value in a variable declared before the `match`. Other
        // blocks, such as a `match` on a temporary, are values like any other.
        if let (K::Block(b, Some(tail)), true) = (&g.kind, matches!(&g.kind, K::Block(_, Some(t)) if matches!(t.kind, K::Local(_)))) {
            self.line("{");
            self.ind += 1;
            self.block(b, false);
            self.ind -= 1;
            self.line("}");
            return self.expr(tail);
        }
        self.temps.push(vec![]);
        let saved = std::mem::take(&mut self.out);
        let c = self.expr(g);
        let c = self.lock_scope(g, c);
        let pre = std::mem::replace(&mut self.out, saved);
        let temps = self.temps.pop().unwrap();
        for (n, t, _) in &temps {
            let d = self.temp_decl(n, t);
            self.line(&d);
        }
        self.out.push_str(&pre);
        let name = self.fresh_name("g");
        let d = self.decl("bool", &name, &c);
        self.line(&d);
        for (n, t, drop) in temps.iter().rev() {
            if *drop {
                let d = self.drop_stmt(t, &format!("&{}", n));
                if !d.is_empty() {
                    self.line(&d);
                }
            }
        }
        self.lname(&name)
    }

    /// Writes code that stores `e` into `target`, or just evaluates it when there is no target.
    fn assign_branch(&mut self, target: Option<&str>, e: &ir::Expr) {
        self.temps.push(vec![]);
        let saved = std::mem::take(&mut self.out);
        match (&e.kind, target) {
            (K::Block(b, tail), _) => {
                self.line("{");
                self.ind += 1;
                self.scopes.push(Scope { drops: vec![], loop_body: false, temp_depth: self.temps.len() });
                for s in &b.stmts {
                    self.stmt(s);
                }
                if let Some(t) = tail {
                    // A value that is not owned may be a view into the tail's temporaries, as
                    // a slice of a literal array in a `match` arm is: they then belong to the
                    // enclosing statement, like a branch's.
                    let view = !self.owned(&t.ty);
                    self.temps.push(vec![]);
                    let inner_saved = std::mem::take(&mut self.out);
                    let v = self.expr(t);
                    let code = std::mem::replace(&mut self.out, inner_saved);
                    let mut temps = self.temps.pop().unwrap();
                    if view {
                        self.temps.last_mut().unwrap().extend(std::mem::take(&mut temps));
                    }
                    self.scopes.last_mut().unwrap().drops.extend(temps.iter().filter(|x| x.2).map(|x| (x.0.clone(), x.1.clone())));
                    for (n, t, _) in &temps {
                        let d = self.temp_decl(n, t);
                        self.line(&d);
                    }
                    self.out.push_str(&code);
                    match target {
                        Some(tg) if t.ty != Ty::Never => self.line(&format!("{} = {};", tg, v)),
                        _ => self.line(&format!("(void)({});", v)),
                    }
                }
                let scope = self.scopes.pop().unwrap();
                if !(always_returns(b) && tail.is_none()) {
                    for (n, t) in scope.drops.iter().rev() {
                        let d = self.exit_stmt(n, t);
                        if !d.is_empty() {
                            self.line(&d);
                        }
                    }
                }
                self.ind -= 1;
                self.line("}");
            }
            (_, Some(tg)) if e.ty != Ty::Never => {
                let v = self.expr(e);
                self.line(&format!("{} = {};", tg, v));
            }
            _ => {
                let v = self.expr(e);
                self.line(&format!("(void)({});", v));
            }
        }
        let code = std::mem::replace(&mut self.out, saved);
        // Temporaries of a branch belong to the enclosing statement.
        let temps = self.temps.pop().unwrap();
        self.temps.last_mut().unwrap().extend(temps);
        self.out.push_str(&code);
    }

    fn pat_cond(&mut self, p: &Pat, v: &str, t: &Ty) -> Option<String> {
        match p {
            Pat::Wild | Pat::Bind(_) => None,
            Pat::Int(n) => {
                let lit = match t {
                    Ty::Int(k) => int_lit(*n, *k),
                    _ => n.to_string(),
                };
                Some(format!("({} == {})", v, lit))
            }
            Pat::Char(c) => Some(format!("({} == {}u)", v, c)),
            Pat::Bool(b) => Some(if *b { format!("({})", v) } else { format!("(!{})", v) }),
            Pat::Str(s) => {
                let lit = format!("UNI_STR({}, {})", c_string(s.as_bytes()), s.len());
                Some(if *t == Ty::String { format!("uni_str_eq(uni_as_str({}), {})", v, lit) } else { format!("uni_str_eq({}, {})", v, lit) })
            }
            Pat::Variant { enum_id, index, args } => {
                // The matched value's own type: in a generic enum's methods the pattern names the
                // template, and the value is an instance.
                let eid = if let Ty::Enum(id) = t { *id } else { *enum_id };
                let e = &self.p.enums[eid];
                let vname = &e.variants[*index].name;
                if e.is_plain() {
                    return Some(format!("({} == {}_{})", v, e.name, vname));
                }
                let mut parts = vec![format!("({}.tag == {}_{})", v, e.name, vname)];
                let fields = e.variants[*index].fields.clone();
                for (a, f) in args.iter().zip(fields.iter()) {
                    if let Some(c) = self.pat_cond(a, &format!("{}.u.{}.{}", v, vname, field_name(&f.name)), &f.ty) {
                        parts.push(c);
                    }
                }
                Some(format!("({})", parts.join(" && ")))
            }
            Pat::Some(inner) | Pat::Ok(inner) | Pat::Err(inner) => {
                let (test, val, it) = match (p, t) {
                    (Pat::Some(_), Ty::Option(i)) if is_ptr_box(&i) => (format!("({} != NULL)", v), v.to_string(), (**i).clone()),
                    (Pat::Some(_), Ty::Option(i)) => (format!("{}.has", v), format!("{}.value", v), (**i).clone()),
                    (Pat::Ok(_), Ty::Result(a, _)) => (format!("!{}.is_err", v), format!("{}.ok", v), (**a).clone()),
                    (Pat::Err(_), Ty::Result(_, e)) => (format!("{}.is_err", v), format!("{}.err", v), (**e).clone()),
                    _ => return None,
                };
                match self.pat_cond(inner, &val, &it) {
                    Some(c) => Some(format!("({} && {})", test, c)),
                    None => Some(test),
                }
            }
            Pat::None => Some(match t {
                Ty::Option(i) if is_ptr_box(&i) => format!("({} == NULL)", v),
                _ => format!("(!{}.has)", v),
            }),
            Pat::Deref(inner) => {
                let Ty::Boxed(it) = t else { return None };
                let it = (**it).clone();
                self.pat_cond(inner, &format!("(*{})", v), &it)
            }
            Pat::Tuple(items) => {
                let Ty::Tuple(ts) = t else { return None };
                let ts = ts.clone();
                let parts: Vec<String> = items.iter().enumerate().filter_map(|(i, p)| self.pat_cond(p, &format!("{}.f{}", v, i), &ts[i])).collect();
                if parts.is_empty() {
                    None
                } else {
                    Some(format!("({})", parts.join(" && ")))
                }
            }
        }
    }

    fn pat_binds(&mut self, p: &Pat, v: &str, t: &Ty, out: &mut Vec<String>) {
        match p {
            Pat::Bind(id) => {
                let l = self.local(*id);
                let ct = self.c_type(&l.ty);
                let d = if l.by_ref { self.decl(&format!("{} *", ct), &l.c_name, &format!("&{}", v)) } else { self.decl(&ct, &l.c_name, v) };
                out.push(d);
            }
            Pat::Variant { enum_id, index, args } => {
                let eid = if let Ty::Enum(id) = t { *id } else { *enum_id };
                let e = &self.p.enums[eid];
                let vd = &e.variants[*index];
                for (a, f) in args.iter().zip(vd.fields.iter()) {
                    self.pat_binds(a, &format!("{}.u.{}.{}", v, vd.name, field_name(&f.name)), &f.ty, out);
                }
            }
            Pat::Some(inner) => match t {
                Ty::Option(i) if is_ptr_box(&i) => self.pat_binds(inner, v, i, out),
                Ty::Option(i) => self.pat_binds(inner, &format!("{}.value", v), i, out),
                _ => {}
            },
            Pat::Ok(inner) => {
                if let Ty::Result(a, _) = t {
                    self.pat_binds(inner, &format!("{}.ok", v), a, out)
                }
            }
            Pat::Err(inner) => {
                if let Ty::Result(_, e) = t {
                    self.pat_binds(inner, &format!("{}.err", v), e, out)
                }
            }
            Pat::Tuple(items) => {
                if let Ty::Tuple(ts) = t {
                    let ts = ts.clone();
                    for (i, p) in items.iter().enumerate() {
                        self.pat_binds(p, &format!("{}.f{}", v, i), &ts[i], out);
                    }
                }
            }
            Pat::Deref(inner) => {
                if let Ty::Boxed(it) = t {
                    let it = (**it).clone();
                    self.pat_binds(inner, &format!("(*{})", v), &it, out);
                }
            }
            _ => {}
        }
    }

    // ---------- expressions ----------

    /// Read access without taking ownership. Fresh owned values become temporaries dropped after the statement.
    fn borrow(&mut self, e: &ir::Expr) -> String {
        if self.fresh(e) {
            let t = self.add_temp(&e.ty, true);
            let v = self.expr(e);
            return format!("(*({{ {} = {}; &{}; }}))", t, v, t);
        }
        self.expr(e)
    }

    /// An lvalue for `e`, making a temporary if needed.
    fn lvalue(&mut self, e: &ir::Expr) -> String {
        if is_lvalue(self.p, e) || self.fresh(e) {
            return self.borrow(e);
        }
        let t = self.add_temp(&e.ty, false);
        let v = self.expr(e);
        format!("(*({{ {} = {}; &{}; }}))", t, v, t)
    }

    fn place(&mut self, e: &ir::Expr) -> String {
        self.expr(e)
    }

    fn addr_arg(&mut self, e: &ir::Expr) -> String {
        let lv = self.lvalue(e);
        format!("&{}", lv)
    }

    /// Generates an expression whose parts run in order: an operator's operands, the parts
    /// of a tuple or list. While a later part runs, what an earlier one points into inside a
    /// `shared mut` object is held, as a call's arguments are.
    fn in_order(&mut self, parts: &[&ir::Expr], ty: &Ty, span: Span, gen: impl FnOnce(&mut Self) -> String) -> String {
        let parts: Vec<(&ir::Expr, ParamMode)> = parts.iter().map(|e| (*e, ParamMode::Read)).collect();
        self.in_order_modes(&parts, ty, span, false, gen)
    }

    /// `in_order` for parts read or changed as `mode` says: the arguments of a builtin.
    /// `place` when the result is a place, which it stays.
    fn in_order_modes(&mut self, parts: &[(&ir::Expr, ParamMode)], ty: &Ty, span: Span, place: bool, gen: impl FnOnce(&mut Self) -> String) -> String {
        let last = parts.iter().rposition(|(e, _)| !is_simple(e)).unwrap_or(0);
        // A builtin that changes one part reads the others while it does, as `text.push(other)`
        // copies from `other` after making room in `text`: what they point into is held until
        // it is done, the last part's too, so that a change to the same place traps.
        let upto = if parts.iter().any(|(_, m)| *m == ParamMode::Mut) { parts.len() } else { last };
        let given: Vec<(&ir::Expr, ParamMode)> = parts[..upto].to_vec();
        let (before, mut after, region) = self.call_guards(&given, span);
        // A part reached through a handle worked out by a call or an index is held from when
        // it has been worked out (`expr`).
        let saved = std::mem::take(&mut self.late_parts);
        let saved_after = std::mem::take(&mut self.late_after);
        if let Some(r) = region {
            for (e, mode) in &given {
                if computed_handle(e) && self.viewed(e, *mode) {
                    self.late_parts.push((*e as *const ir::Expr as usize, r));
                }
            }
        }
        let code = gen(self);
        after.push_str(&std::mem::replace(&mut self.late_after, saved_after));
        self.late_parts = saved;
        if let Some(r) = region {
            self.close_region(r);
        }
        if before.is_empty() && after.is_empty() {
            return code;
        }
        if matches!(ty, Ty::Void | Ty::Never) {
            return format!("({{ {}{}; {}}})", before, code, after);
        }
        let (ct, r) = (self.c_type(ty), self.fresh_name("cr"));
        if let Some(inner) = deref_inner(&code) {
            return format!("(*({{ {}{} *{} = {}; {}{}; }}))", before, ct, r, inner, after, r);
        }
        if place {
            return format!("(*({{ {}{} *{} = &({}); {}{}; }}))", before, ct, r, code, after, r);
        }
        format!("({{ {}{} {} = {}; {}{}; }})", before, ct, r, code, after, r)
    }

    /// Whether the place `e` may be inside a `shared mut` object: reached through a handle, or
    /// through a view that may point into one.
    fn inside_shared(&self, e: &ir::Expr) -> bool {
        match &e.kind {
            K::Coerce(Coerce::SharedDeref, h) => matches!(h.ty, Ty::Shared(_, true)) || self.inside_shared(h),
            K::Local(id) => self.origins.contains_key(id),
            K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) | K::Coerce(_, b) => self.inside_shared(b),
            K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, args) => self.inside_shared(&args[0].expr),
            K::Iter(l) if l.gives_view() => self.inside_shared(&l.seq),
            _ => false,
        }
    }

    /// Whether a call given `e` this way reads what it points into.
    fn viewed(&self, e: &ir::Expr, mode: ParamMode) -> bool {
        mode == ParamMode::Mut || (mode == ParamMode::Read && (self.owned(&e.ty) || crate::check::is_view_type(&e.ty)))
    }

    /// The address of a `mut` argument, which the call may change.
    fn mut_arg(&mut self, e: &ir::Expr) -> String {
        // Held once it has been worked out and its change counted (`in_order_modes`).
        let key = e as *const ir::Expr as usize;
        if let Some(i) = self.late_parts.iter().position(|(p, _)| *p == key) {
            let (_, region) = self.late_parts.remove(i);
            let code = self.mut_arg(e);
            let (code, dec) = self.late_hold(e, &code, false, region, true, true);
            self.late_after.push_str(&dec);
            return code;
        }
        let saved = std::mem::replace(&mut self.string_write, string_byte(e));
        let lv = self.lvalue(e);
        self.string_write = saved;
        match self.shared_bump(e, e.span) {
            // The handle is known once the place is worked out.
            Some(bump) if computed_handle(e) => {
                let ct = self.c_type(&e.ty);
                let p = self.fresh_name("p");
                format!("({{ {} *{} = &{}; {}; {}; }})", ct, p, lv, bump, p)
            }
            Some(bump) => format!("({}, &{})", bump, lv),
            None => format!("&{}", lv),
        }
    }

    // ---------- `shared mut` values changed while viewed ----------
    //
    // Changing a `shared mut` object through one handle while a view made through another
    // is still used cannot be seen by the compiler (SPEC.md section 15). Every change adds
    // one to a counter kept in the object for the place changed, and a view kept in a
    // variable remembers the counters of the places that overlap what it points into; using
    // the view after they moved stops the program. Paths of fields are compared exactly as
    // the compiler compares them, so a program it accepts is never stopped. Every build has
    // these checks; a release build leaves out those that cannot fail (`decide_sites`).

    /// The `shared mut` object a place is inside, with the path to it from the object's value.
    fn shared_origin(&mut self, e: &ir::Expr) -> Option<Origin> {
        let (seg, base) = match &e.kind {
            K::Coerce(Coerce::SharedDeref, h) => {
                // A `shared` object never changes, but the place holding its handle may be in
                // a `shared mut` one, and replacing the handle may free the object: a view into
                // it depends on that place.
                if let Ty::Shared(_, false) = &h.ty {
                    let mut o = self.shared_origin(h)?;
                    o.deep = true;
                    return Some(o);
                }
                let Ty::Shared(inner, true) = &h.ty else { return None };
                // A handle worked out by a call or an index is kept in a variable where the
                // place is generated (`handle_vars`), so it is not worked out again.
                let handle = if is_simple(h) { self.expr(h) } else { self.handle_vars.get(&(h.span.lo, h.span.hi))?.clone() };
                let ty = (**inner).clone();
                let outer = self.shared_origin(h).filter(|o| !o.dynamic).map(|mut o| {
                    o.guard = None;
                    Box::new(o)
                });
                return Some(Origin { object: handle, ty, path: vec![], deep: false, guard: None, region: 0, dynamic: false, outer, held: None });
            }
            K::Local(id) => return self.origins.get(id).cloned(),
            K::Field(b, i) => (*i as u32, b),
            K::TupleField(b, i) => (0x1_0000 | *i as u32, b),
            K::ErrorMessage(b) => (0xF_0000, b),
            K::Unwrap(b) => (0xF_0001, b),
            K::Coerce(Coerce::BoxDeref, b) => (0xF_0002, b),
            K::Index(b, _) => {
                if matches!(b.ty, Ty::Ptr(_)) {
                    return None;
                }
                let mut o = self.shared_origin(b)?;
                o.deep = true;
                return Some(o);
            }
            K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, args) => {
                let mut o = self.shared_origin(&args[0].expr)?;
                o.deep = true;
                return Some(o);
            }
            K::Iter(l) if l.gives_view() => {
                let mut o = self.shared_origin(&l.seq)?;
                o.deep = true;
                return Some(o);
            }
            K::SliceRange(b, _, _, _) | K::Coerce(Coerce::StrView | Coerce::ListSlice | Coerce::ArraySlice | Coerce::Views, b) => return self.shared_origin(b),
            K::Builtin(b, args) if b.is_text_part() => return self.shared_origin(&args[0].expr),
            // A returned view points into what the function was given.
            K::Call(f, _, args, _) if crate::check::is_view_type(&e.ty) || self.p.fns[*f].ret_ref => {
                for a in args {
                    if a.mode != ParamMode::Own {
                        if let Some(o) = self.shared_origin(&a.expr) {
                            return Some(o);
                        }
                    }
                }
                return None;
            }
            _ => return None,
        };
        let mut o = self.shared_origin(base)?;
        if !o.deep {
            o.path.push(seg);
        }
        Some(o)
    }

    /// The changes, by index in `shared_changes`, that a view of this kind depends on.
    fn check_reads(&self, ty: &Ty, path: &[u32], deep: bool, is_loop: bool) -> Vec<usize> {
        let Some((_, changes)) = self.shared_changes.iter().find(|(t, _)| t == ty) else { return vec![] };
        let mut out = vec![];
        for (k, (cpath, cdeep)) in changes.iter().enumerate() {
            let overlap = cpath.iter().zip(path).all(|(a, b)| a == b);
            // Changing one element in place leaves a loop's sequence as it was.
            let in_place = is_loop && !deep && *cdeep && cpath[..] == *path;
            if overlap && !in_place {
                out.push(k);
            }
        }
        out
    }

    /// The holds, by index in `shared_holds`, that a change at this place must not meet.
    fn held_reads(&self, ty: &Ty, path: &[u32]) -> Vec<usize> {
        let Some((_, holds)) = self.shared_holds.iter().find(|(t, _)| t == ty) else { return vec![] };
        holds.iter().enumerate().filter(|(_, (hpath, _))| hpath.iter().zip(path).all(|(a, b)| a == b)).map(|(j, _)| j).collect()
    }

    /// Decides which pieces of the `shared mut` checks are kept. A debug build keeps them all.
    /// A release build keeps a view's or a loop's check only if what runs while it is in force
    /// (its region, with every function that may be called from there) may change a place it
    /// depends on, and a hold only if what runs during the call may change what is held. A
    /// change is counted only if a check that is kept reads the counter, and checked against
    /// holds only if a hold it would meet is kept. Leaving out a check that could never fail
    /// changes nothing a program does.
    fn decide_sites(&self) -> Sites {
        let all = !self.opts.release || self.opts.dev || self.only.is_some();
        // What each function may change, with what it calls, worked out until nothing grows.
        // Display functions are called from printing, so every region may call them.
        let mut implicit: Vec<usize> = vec![];
        // So are `drop` and `copy`, wherever values are dropped or copied.
        let implicit_fns = self.p.structs.iter().flat_map(|s| [s.display_fn, s.drop_fn, s.copy_fn]).chain(self.p.enums.iter().flat_map(|e| [e.display_fn, e.drop_fn, e.copy_fn]));
        for f in implicit_fns.flatten() {
            // One that is not generated is never called.
            if self.fn_regions.contains_key(&f) {
                implicit.push(f);
            }
        }
        type Effect = (HashSet<(Ty, usize)>, bool);
        let mut effects: HashMap<usize, Effect> = HashMap::new();
        let reach = |r: &Region, effects: &HashMap<usize, Effect>| -> Effect {
            let mut e: Effect = (r.changes.iter().cloned().collect(), r.any);
            for f in r.calls.iter().chain(&implicit) {
                match effects.get(f) {
                    Some((c, any)) => {
                        e.0.extend(c.iter().cloned());
                        e.1 |= *any;
                    }
                    // C, or a function not generated here: anything may happen.
                    None if !self.fn_regions.contains_key(f) => e.1 = true,
                    None => {}
                }
            }
            e
        };
        if !all {
            loop {
                let mut grew = false;
                for (&f, &r) in &self.fn_regions {
                    let e = reach(&self.regions[r], &effects);
                    let old = effects.entry(f).or_default();
                    if e.1 != old.1 || e.0.len() != old.0.len() {
                        *old = e;
                        grew = true;
                    }
                }
                if !grew {
                    break;
                }
            }
        }
        let may_change = |region: usize, ty: &Ty, ks: &[usize]| -> bool {
            if all {
                return true;
            }
            let (changes, any) = reach(&self.regions[region], &effects);
            !ks.is_empty() && (any || ks.iter().any(|k| changes.contains(&(ty.clone(), *k))))
        };
        let check_fn = |name: &str| self.shared_checks.iter().find(|c| c.0 == name).map(|(_, t, p, d, l)| (t.clone(), self.check_reads(t, p, *d, *l)));
        let mut keep = vec![false; self.sites.len()];
        let mut read: HashSet<(Ty, usize)> = HashSet::new();
        let mut held: HashSet<(Ty, usize)> = HashSet::new();
        for name in &self.kept_checks {
            if let Some((ty, ks)) = check_fn(name) {
                read.extend(ks.into_iter().map(|k| (ty.clone(), k)));
            }
        }
        for (_, ty, j) in &self.shared_hold_fns {
            held.insert((ty.clone(), *j));
        }
        for (i, site) in self.sites.iter().enumerate() {
            match site {
                Site::Check { region, func } => {
                    let Some((ty, ks)) = check_fn(func) else { continue };
                    if may_change(*region, &ty, &ks) {
                        keep[i] = true;
                        read.extend(ks.into_iter().map(|k| (ty.clone(), k)));
                    }
                }
                Site::Hold { region, ty, j, lent } => {
                    let hpath = self.shared_holds.iter().find(|(t, _)| t == ty).map(|(_, h)| h[*j].0.clone()).unwrap_or_default();
                    let changes = self.shared_changes.iter().find(|(t, _)| t == ty).map(|(_, c)| c.clone()).unwrap_or_default();
                    let ks: Vec<usize> = changes.iter().enumerate().filter(|(_, (cpath, _))| cpath.iter().zip(&hpath).all(|(a, b)| a == b)).map(|(k, _)| k).collect();
                    // Where a view may be made through a handle is not followed: a place lent
                    // as `mut` is held if any view of it is made anywhere.
                    let viewed = *lent && self.shared_lent_fns.iter().any(|(_, t, path)| t == ty && self.held_reads(t, path).contains(j));
                    if viewed || may_change(*region, ty, &ks) {
                        keep[i] = true;
                        held.insert((ty.clone(), *j));
                    }
                }
                _ => {}
            }
        }
        for (i, site) in self.sites.iter().enumerate() {
            match site {
                Site::Bump { ty, k } => keep[i] = all || read.contains(&(ty.clone(), *k)),
                Site::HoldCheck { func } => {
                    let Some((_, ty, path, _)) = self.shared_held_fns.iter().find(|c| c.0 == *func) else { continue };
                    keep[i] = all || self.held_reads(ty, path).iter().any(|j| held.contains(&(ty.clone(), *j)));
                }
                Site::LentCheck { func } => {
                    let Some((_, ty, path)) = self.shared_lent_fns.iter().find(|c| c.0 == *func) else { continue };
                    keep[i] = all || self.held_reads(ty, path).iter().any(|j| held.contains(&(ty.clone(), *j)));
                }
                _ => {}
            }
        }
        // The counters kept are numbered in order, for each type.
        let mut ver = HashMap::new();
        for (ty, changes) in &self.shared_changes {
            for k in 0..changes.len() {
                if all || read.contains(&(ty.clone(), k)) {
                    let n = ver.keys().filter(|(t, _): &&(Ty, usize)| t == ty).count();
                    ver.insert((ty.clone(), k), n);
                }
            }
        }
        let mut hold = HashMap::new();
        for (ty, holds) in &self.shared_holds {
            for j in 0..holds.len() {
                if all || held.contains(&(ty.clone(), j)) {
                    let n = hold.keys().filter(|(t, _): &&(Ty, usize)| t == ty).count();
                    hold.insert((ty.clone(), j), n);
                }
            }
        }
        let index = self
            .sites
            .iter()
            .map(|s| match s {
                Site::Bump { ty, k } => ver.get(&(ty.clone(), *k)).copied(),
                Site::Hold { ty, j, .. } => hold.get(&(ty.clone(), *j)).copied(),
                _ => None,
            })
            .collect();
        Sites { keep, index, ver, hold }
    }

    /// The index of `key` in the list kept for `ty`, added if it is new.
    fn class_index(lists: &mut Vec<(Ty, Vec<(Vec<u32>, bool)>)>, ty: &Ty, key: (Vec<u32>, bool)) -> usize {
        match lists.iter_mut().find(|(t, _)| t == ty) {
            Some((_, list)) => match list.iter().position(|c| *c == key) {
                Some(k) => k,
                None => {
                    list.push(key);
                    list.len() - 1
                }
            },
            None => {
                lists.push((ty.clone(), vec![key]));
                0
            }
        }
    }

    /// C that counts a change to `place`, if it is inside a `shared mut` object, after
    /// checking that no call in progress was given what it changes.
    fn shared_bump(&mut self, place: &ir::Expr, span: Span) -> Option<String> {
        // `map[key] = value` may add an entry, which changes the map itself.
        let target = match &place.kind {
            K::Index(m, _) if matches!(m.ty, Ty::Map(..)) => &**m,
            _ => place,
        };
        let o = self.shared_origin(target)?;
        if o.dynamic {
            return None;
        }
        let rt = self.rc_type(&o.ty);
        let k = Self::class_index(&mut self.shared_changes, &o.ty, (o.path.clone(), o.deep));
        self.note(|r| r.changes.push((o.ty.clone(), k)));
        let mut bump = self.optional(Site::Bump { ty: o.ty.clone(), k }, format!("(({} *)({}))->ver[\u{4}]++", rt, o.object));
        // A change made through a mutable view does not end it, nor the mutable views it was
        // made from: each counts the change as seen, if it is one of those it depends on.
        if let Some(root) = crate::check::place_root(target).filter(|r| self.mutable_view(*r)) {
            let mut through = vec![root];
            through.extend(self.mut_via.get(&root).cloned().unwrap_or_default());
            for v in through {
                if let Some(Origin { guard: Some((seen, _)), dynamic: false, path, .. }) = self.origins.get(&v) {
                    if o.path.iter().zip(path).all(|(a, b)| a == b) {
                        bump = format!("{}, {}++", bump, seen);
                    }
                }
            }
        }
        if self.own_holds.contains(&(place.span.lo, place.span.hi)) {
            return Some(bump);
        }
        let held = self.shared_held_fn(&o);
        let check = self.optional(Site::HoldCheck { func: held.clone() }, format!("uni_hold_check({}({}), {})", held, o.object, self.loc(span)));
        Some(format!("{}, {}", check, bump))
    }

    /// C that is kept or left out as `site` decides once the program is generated. A
    /// counter's index in it is written `\u{4}`, since the counters kept are numbered then.
    fn optional(&mut self, site: Site, code: String) -> String {
        self.sites.push(site);
        Self::optional_again(self.sites.len() - 1, code)
    }

    /// More C decided by the same site.
    fn optional_again(site: usize, code: String) -> String {
        format!("\u{1}{}\u{2}{}\u{3}", site, code)
    }

    /// Starts a region: what is generated until `close_region` is noted in it.
    fn open_region(&mut self) -> usize {
        self.regions.push(Region::default());
        let r = self.regions.len() - 1;
        self.open_regions.push(r);
        r
    }

    fn close_region(&mut self, r: usize) {
        if let Some(i) = self.open_regions.iter().rposition(|&x| x == r) {
            self.open_regions.remove(i);
        }
    }

    /// Notes what is about to be generated in every open region.
    fn note(&mut self, f: impl Fn(&mut Region)) {
        for &r in &self.open_regions {
            f(&mut self.regions[r]);
        }
    }

    /// `mut x = place`, a `for mut` element or a `mut` binding.
    fn mutable_view(&self, id: usize) -> bool {
        let l = self.local(id);
        l.by_ref && l.mutable && matches!(l.kind, LocalKind::View | LocalKind::Owning)
    }

    /// The function that adds up the calls holding what a change at this place would touch.
    fn shared_held_fn(&mut self, o: &Origin) -> String {
        let found = self.shared_held_fns.iter().find(|(_, t, p, d)| *t == o.ty && *p == o.path && *d == o.deep).map(|c| c.0.clone());
        if let Some(name) = found {
            return name;
        }
        self.rc_type(&o.ty);
        let name = format!("uni_held_{}", self.shared_held_fns.len());
        self.shared_held_fns.push((name.clone(), o.ty.clone(), o.path.clone(), o.deep));
        name
    }

    /// The function that adds up the holds of calls given what a view of this kind views as
    /// `mut`.
    fn shared_lent_fn(&mut self, o: &Origin) -> String {
        let found = self.shared_lent_fns.iter().find(|(_, t, p)| *t == o.ty && *p == o.path).map(|c| c.0.clone());
        if let Some(name) = found {
            return name;
        }
        self.rc_type(&o.ty);
        let name = format!("uni_lent_{}", self.shared_lent_fns.len());
        self.shared_lent_fns.push((name.clone(), o.ty.clone(), o.path.clone()));
        name
    }

    /// C that checks, as a view is made of the place `o` names (one link of an origin, with
    /// its object), that no call in progress was given that place as `mut`: the call may
    /// change it through its parameter, which no counter sees, while the view is used.
    fn lent_check(&mut self, o: &Origin, span: Span) -> String {
        if o.dynamic {
            return String::new();
        }
        let f = self.shared_lent_fn(o);
        let check = format!("uni_lent_check({}({}), {})", f, o.object, self.loc(span));
        format!("{}; ", self.optional(Site::LentCheck { func: f }, check))
    }

    /// The function that counts a call as holding, or no longer holding, a place of this kind,
    /// for a `var` view given to a call. Such holds are always kept.
    fn shared_hold_fn(&mut self, o: &Origin) -> String {
        let j = Self::class_index(&mut self.shared_holds, &o.ty, (o.path.clone(), o.deep));
        let found = self.shared_hold_fns.iter().find(|(_, t, k)| *t == o.ty && *k == j).map(|c| c.0.clone());
        if let Some(name) = found {
            return name;
        }
        self.rc_type(&o.ty);
        let name = format!("uni_hold_{}", self.shared_hold_fns.len());
        self.shared_hold_fns.push((name.clone(), o.ty.clone(), j));
        name
    }

    /// The function that adds up the counters a view of this kind depends on.
    fn shared_check_fn(&mut self, o: &Origin, is_loop: bool) -> String {
        let found = self.shared_checks.iter().find(|(_, t, p, d, l)| *t == o.ty && *p == o.path && *d == o.deep && *l == is_loop).map(|c| c.0.clone());
        if let Some(name) = found {
            return name;
        }
        self.rc_type(&o.ty);
        let name = format!("uni_ver_{}", self.shared_checks.len());
        self.shared_checks.push((name.clone(), o.ty.clone(), o.path.clone(), o.deep, is_loop));
        name
    }

    /// A local was just given its value from `from`. If that makes it a view into a
    /// `shared mut` object, the counters it depends on are remembered beside it.
    fn guard_local(&mut self, id: usize, from: &ir::Expr, path: &[u32], element: bool) {
        self.origins.remove(&id);
        let l = self.local(id);
        let points = l.by_ref || crate::check::is_view_type(&l.ty) || (l.kind == LocalKind::View && self.owned(&l.ty));
        if !points {
            return;
        }
        let rebound = l.mutable && !l.by_ref;
        let origin = self.shared_origin(from);
        // A `var` view may be pointed somewhere else later, and a view made from one does not
        // know where that points: what they depend on is kept in variables.
        if rebound || origin.as_ref().map(|o| o.dynamic).unwrap_or(false) {
            // One guard for each place it may depend on, outermost first: a place holding a
            // handle may be on the way (`Origin::outer`).
            let mut o: Option<Origin> = None;
            for _ in 0..self.handle_depth() {
                let (object, seen, f, h) = (self.fresh_name("gb"), self.fresh_name("gs"), self.fresh_name("gf"), self.fresh_name("gh"));
                for (ct, n) in [("void *", &object), ("uint32_t", &seen), ("uni_ver_fn", &f), ("uni_hold_fn", &h)] {
                    let d = self.decl(ct, n, "0");
                    self.line(&d);
                }
                let guard = Some((self.lname(&seen), self.lname(&f)));
                let held = Some(self.lname(&h));
                o = Some(Origin { object: self.lname(&object), ty: Ty::Poison, path: vec![], deep: true, guard, region: 0, dynamic: true, outer: o.map(Box::new), held });
            }
            let o = o.expect("a guard");
            self.point_guard(&o, origin, from.span);
            self.origins.insert(id, o);
            return;
        }
        let Some(mut o) = origin else { return };
        if !o.deep {
            o.path.extend_from_slice(path);
            o.deep = element;
        }
        self.remember(&mut o, from.span);
        if l.by_ref && l.mutable {
            let mut via = vec![];
            if let Some(r) = crate::check::place_root(from).filter(|r| *r != id && self.mutable_view(*r) && self.origins.contains_key(r)) {
                via.push(r);
                via.extend(self.mut_via.get(&r).cloned().unwrap_or_default());
            }
            self.mut_via.insert(id, via);
        }
        self.origins.insert(id, o);
    }

    /// Keeps the object of a view, and of each place holding a handle on the way to it, in
    /// variables, with the counters they depend on as they are now. A mutable view (`mut x =
    /// place`, a `for mut` element, a `mut` binding) is checked too: changes made through it
    /// are counted, and it takes the counters again after each, so only changes made through
    /// other handles stop it (`shared_bump`).
    fn remember(&mut self, o: &mut Origin, span: Span) {
        if let Some(outer) = &mut o.outer {
            let mut outer = (**outer).clone();
            self.remember(&mut outer, span);
            o.outer = Some(Box::new(outer));
        }
        let object = self.fresh_name("gb");
        let d = self.decl("void *", &object, &format!("(void *)({})", o.object));
        self.line(&d);
        o.object = self.lname(&object);
        o.guard = None;
        let check = self.lent_check(o, span);
        self.line(check.trim_end());
        let f = self.shared_check_fn(o, false);
        let seen = self.fresh_name("gs");
        let d = self.decl("uint32_t", &seen, &format!("{}({})", f, o.object));
        self.line(&d);
        o.guard = Some((self.lname(&seen), f));
        o.region = self.view_regions.last().copied().unwrap_or(0);
    }

    /// The places a view depends on: each place holding a handle on the way, outermost
    /// first, then the view itself.
    fn links(o: &Origin) -> Vec<Origin> {
        let mut out = match &o.outer {
            Some(outer) => Self::links(outer),
            None => vec![],
        };
        out.push(o.clone());
        out
    }

    /// Sets the variables of a `var` view's guards for the value it was just given: the
    /// innermost for the place it points into, those before it for the places holding a
    /// handle on the way, and none for the rest.
    fn point_guard(&mut self, guard: &Origin, value: Option<Origin>, span: Span) {
        let slots = Self::links(guard);
        let mut values = value.map(|v| Self::links(&v)).unwrap_or_default();
        // `handle_depth` counts every place on the way, so this does not happen.
        if values.len() > slots.len() {
            values.drain(..values.len() - slots.len());
        }
        let unused = slots.len() - values.len();
        for (k, slot) in slots.iter().enumerate() {
            let (Some((seen, f)), Some(h)) = (&slot.guard, &slot.held) else { continue };
            if k < unused {
                self.line(&format!("{} = 0;", slot.object));
                continue;
            }
            match &values[k - unused] {
                Origin { object, guard: Some((s2, f2)), dynamic: true, held: Some(h2), .. } => {
                    self.line(&format!("{} = {}; {} = {}; {} = {}; {} = {};", slot.object, object, seen, s2, f, f2, h, h2));
                }
                Origin { dynamic: true, .. } => self.line(&format!("{} = 0;", slot.object)),
                o => {
                    let vf = self.shared_check_fn(o, false);
                    self.kept_checks.insert(vf.clone());
                    let hf = self.shared_hold_fn(o);
                    let check = self.lent_check(o, span);
                    self.line(&format!("{}{} = (void *)({}); {} = {}({}); {} = {}; {} = {};", check, slot.object, o.object, seen, vf, slot.object, f, vf, h, hf));
                }
            }
        }
    }

    /// How many places holding a handle a view in this function can depend on, with the
    /// place it points into: the longest chain of `shared mut` handles in one of its places.
    fn handle_depth(&mut self) -> usize {
        if let Some(d) = self.handle_depth {
            return d;
        }
        // Follows `shared_origin`.
        fn chain(e: &ir::Expr) -> usize {
            match &e.kind {
                K::Coerce(Coerce::SharedDeref, h) => usize::from(matches!(h.ty, Ty::Shared(_, true))) + chain(h),
                K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Index(b, _) | K::SliceRange(b, _, _, _) | K::Coerce(_, b) => chain(b),
                K::Call(_, _, args, _) | K::Builtin(_, args) => args.iter().map(|a| chain(&a.expr)).max().unwrap_or(0),
                _ => 0,
            }
        }
        let mut body = self.f.expect("a function").body.clone();
        let mut d = 1;
        ir::walk_block_mut(&mut body, &mut |e| d = d.max(chain(e)));
        self.handle_depth = Some(d);
        d
    }

    /// A `for` loop is about to go through `seq`. If that is inside a `shared mut` object, its
    /// counters are remembered now; the returned check runs at the start of every pass. The
    /// loop's region is open.
    fn loop_guard(&mut self, seq: &ir::Expr) -> Option<String> {
        let o = self.shared_origin(seq)?;
        let links = Self::links(&o);
        let mut checks = String::new();
        for (k, o) in links.iter().enumerate() {
            if o.dynamic {
                // A `var` view: where it points as the loop starts.
                let (decls, check) = self.dynamic_check(o, seq.span, true);
                for (ct, n, v) in decls {
                    let d = self.decl(ct, &n, &v);
                    self.line(&d);
                }
                checks.push_str(&check);
                continue;
            }
            // A place holding a handle on the way is a view of the handle, not a sequence.
            let f = self.shared_check_fn(o, k + 1 == links.len());
            let (object, seen) = (self.fresh_name("gb"), self.fresh_name("gs"));
            let d = self.decl("void *", &object, &format!("(void *)({})", o.object));
            self.line(&d);
            let object = self.lname(&object);
            let mut at = o.clone();
            at.object = object.clone();
            let check = self.lent_check(&at, seq.span);
            self.line(check.trim_end());
            let d = self.decl("uint32_t", &seen, &format!("{}({})", f, object));
            self.line(&d);
            let region = self.view_regions.last().copied().unwrap_or(0);
            let check = format!("uni_view_check({}({}), {}, {})", f, object, self.lname(&seen), self.loc(seq.span));
            checks.push_str(&format!("{}; ", self.optional(Site::Check { region, func: f }, check)));
        }
        Some(checks.trim_end().to_string())
    }

    /// A step of an iterator chain is given an element, a view into a `shared mut` object:
    /// its uses are checked, as a `for` loop's element is, against the counters as they were
    /// when the element was taken (`element` says where those are; `taken` keeps them once
    /// taken, with the C that takes them at the start of `body`).
    fn guard_element(&mut self, p: usize, element: &[Origin], region: usize, guarded: &mut Vec<usize>, taken: &mut Option<(String, Option<Origin>)>, body: &mut String) {
        let l = self.local(p);
        if element.is_empty() || !(l.by_ref || crate::check::is_view_type(&l.ty) || (l.kind == LocalKind::View && self.owned(&l.ty))) {
            return;
        }
        if taken.is_none() {
            let mut code = String::new();
            let mut prev: Option<Origin> = None;
            for link in element {
                let mut o = link.clone();
                o.outer = prev.map(Box::new);
                if !o.dynamic {
                    o.guard = None;
                    let f = self.shared_check_fn(&o, false);
                    let seen = self.fresh_name("gs");
                    code.push_str(&format!("uint32_t {} = {}({}); ", seen, f, o.object));
                    o.guard = Some((seen, f));
                    o.region = region;
                }
                prev = Some(o);
            }
            *body = format!("{}{}", code, body);
            *taken = Some((code, prev));
        }
        if let Some((_, Some(o))) = taken {
            self.origins.insert(p, o.clone());
            guarded.push(p);
            // The steps before may have changed the object, and those after may.
            self.use_checks = true;
            self.ran = true;
        }
    }

    /// A copy of a `var` view's guard as it is now, to check later: the variables to declare,
    /// with their C type and value, and the check, which is always kept. `local` when the
    /// variables are declared with `decl`, which may put them in an async function's frame.
    fn dynamic_check(&mut self, o: &Origin, span: Span, local: bool) -> (Vec<(&'static str, String, String)>, String) {
        let Some((seen, f)) = o.guard.clone() else { return (vec![], String::new()) };
        let (object, s2, f2) = (self.fresh_name("gb"), self.fresh_name("gs"), self.fresh_name("gf"));
        let decls = vec![("void *", object.clone(), o.object.clone()), ("uint32_t", s2.clone(), seen), ("uni_ver_fn", f2.clone(), f)];
        let (object, s2, f2) = if local { (self.lname(&object), self.lname(&s2), self.lname(&f2)) } else { (object, s2, f2) };
        (decls, format!("if ({}) uni_view_check({}({}), {}, {}); ", object, f2, object, s2, self.loc(span)))
    }

    /// A call is given places inside `shared mut` objects, to read or to change. While it
    /// runs, the object counts them as held, and a change to what is held, made through any
    /// handle, stops the program where it is made. A view a borrowed closure argument uses is
    /// held too, since the call may run the closure. Returns the C to put before the call and
    /// the C to put after it, and the region opened for what the call runs, which the caller
    /// closes once the call and its arguments are generated.
    fn call_guards(&mut self, args: &[(&ir::Expr, ParamMode)], span: Span) -> (String, String, Option<usize>) {
        let (mut before, mut after) = (String::new(), String::new());
        let mut given: Vec<(&ir::Expr, ParamMode)> = vec![];
        for &(e, mode) in args {
            match &e.kind {
                K::Closure(c) if !c.owned && mode == ParamMode::Read => {
                    for x in &c.captures {
                        if matches!(x.kind, K::Local(id) if self.origins.contains_key(&id)) {
                            given.push((x, ParamMode::Read));
                        }
                    }
                }
                _ => given.push((e, mode)),
            }
        }
        // A view given to a call lasts until it returns, and only something the call is given
        // can change, meanwhile, a place lent as `mut` to a call in progress: such a view is
        // checked against those (`lent_check`) when the call may change something.
        let changes = args.iter().any(|(e, mode)| *mode == ParamMode::Mut || matches!(&e.kind, K::Closure(c) if !c.owned));
        let mut region = None;
        let mut held: Vec<(&ir::Expr, ParamMode, Origin)> = vec![];
        for (e, mode) in given {
            let viewed = mode == ParamMode::Read && (self.owned(&e.ty) || crate::check::is_view_type(&e.ty));
            if !viewed && mode != ParamMode::Mut {
                continue;
            }
            if computed_handle(e) {
                // Held once it is worked out (`late_holds`).
                region.get_or_insert_with(|| self.open_region());
                continue;
            }
            let Some(o) = self.shared_origin(e) else { continue };
            // The places holding a handle on the way are read.
            let links = Self::links(&o);
            for (k, o) in links.iter().enumerate() {
                held.push((e, if k + 1 == links.len() { mode } else { ParamMode::Read }, o.clone()));
            }
        }
        // What is read is held before a change is checked against the holds, so that a call
        // that changes one argument cannot change what another points into.
        held.sort_by_key(|(_, mode, _)| *mode == ParamMode::Mut);
        for (e, mode, o) in held {
            let object = self.fresh_name("gb");
            if o.dynamic {
                // Where a `var` view points is known only as the program runs: it is checked
                // when the call comes back.
                // It is held as it is now, through the function its guard keeps.
                let (Some((_, f)), Some(h)) = (&o.guard, &o.held) else { continue };
                let (seen, hf) = (self.fresh_name("gs"), self.fresh_name("gh"));
                // A place given as `mut` counts in the upper half of its hold (`uni_lent_check`).
                let n = if mode == ParamMode::Mut { "0x10000" } else { "1" };
                before.push_str(&format!("void *{} = {}; uni_hold_fn {} = {}; uint32_t {} = 0; if ({}) {{ {} = {}({}); {}({}, {}); }} ", object, o.object, hf, h, seen, object, seen, f, object, hf, object, n));
                after.push_str(&format!("if ({}) {{ {}({}, -{}); uni_view_check({}({}), {}, {}); }} ", object, hf, object, n, f, object, seen, self.loc(span)));
                continue;
            }
            let rt = self.rc_type(&o.ty);
            if mode == ParamMode::Mut {
                // The call's own change is checked here, before the call holds the place.
                let held = self.shared_held_fn(&o);
                let check = self.optional(Site::HoldCheck { func: held.clone() }, format!("uni_hold_check({}({}), {})", held, o.object, self.loc(e.span)));
                before.push_str(&format!("{}; ", check));
                self.own_holds.insert((e.span.lo, e.span.hi));
            } else if changes {
                // The view the call is given is made here.
                let check = self.lent_check(&o, e.span);
                before.push_str(&check);
            }
            let r = *region.get_or_insert_with(|| self.open_region());
            let j = Self::class_index(&mut self.shared_holds, &o.ty, (o.path.clone(), o.deep));
            let lent = mode == ParamMode::Mut;
            self.sites.push(Site::Hold { region: r, ty: o.ty.clone(), j, lent });
            let site = self.sites.len() - 1;
            // A place given as `mut` counts in the upper half of its hold (`uni_lent_check`).
            let by = if lent { "0x10000" } else { "1" };
            before.push_str(&format!("{} *{} = ({} *)({}); {}; ", rt, object, rt, o.object, Self::optional_again(site, format!("uni_hold_on(&{}->hold[\u{4}], {})", object, by))));
            after.push_str(&format!("{}; ", Self::optional_again(site, format!("uni_hold_off(&{}->hold[\u{4}], {})", object, by))));
        }
        (before, after, region)
    }

    /// After a call's arguments are generated: an argument reached through a handle worked
    /// out by a call or an index (whose object `call_guards` could not know yet) is held from
    /// when it has been worked out. Its C in `out` is changed to do that; returns the C to put
    /// after the call.
    fn late_holds(&mut self, given: &[(&ir::Expr, ParamMode)], out: &mut [String], region: Option<usize>) -> String {
        let mut after = String::new();
        let Some(region) = region else { return after };
        let changes = given.iter().any(|(e, mode)| *mode == ParamMode::Mut || matches!(&e.kind, K::Closure(c) if !c.owned));
        for (i, &(e, mode)) in given.iter().enumerate() {
            if !self.viewed(e, mode) || !computed_handle(e) || i >= out.len() {
                continue;
            }
            let (code, dec) = self.late_hold(e, &out[i], false, region, mode == ParamMode::Mut, changes);
            out[i] = code;
            after.push_str(&dec);
        }
        after
    }

    /// Holds what `e`, whose C is `code`, points into from when it has been worked out (see
    /// `late_holds`). Returns the C for `e` that does that, a place still when `place`, and
    /// the C that gives the hold back.
    fn late_hold(&mut self, e: &ir::Expr, code: &str, place: bool, region: usize, mutable: bool, changes: bool) -> (String, String) {
        let Some(o) = self.shared_origin(e).filter(|o| !o.dynamic) else { return (code.to_string(), String::new()) };
        let (mut inc, mut dec) = (String::new(), String::new());
        let links = Self::links(&o);
        for (k, o) in links.iter().enumerate() {
            let lent = mutable && k + 1 == links.len();
            if !lent && changes {
                inc.push_str(&self.lent_check(o, e.span));
            }
            let rt = self.rc_type(&o.ty);
            let j = Self::class_index(&mut self.shared_holds, &o.ty, (o.path.clone(), o.deep));
            self.sites.push(Site::Hold { region, ty: o.ty.clone(), j, lent });
            let site = self.sites.len() - 1;
            let object = format!("(({} *)({}))", rt, o.object);
            let by = if lent { "0x10000" } else { "1" };
            inc.push_str(&format!("{}; ", Self::optional_again(site, format!("uni_hold_on(&{}->hold[\u{4}], {})", object, by))));
            dec.push_str(&format!("{}; ", Self::optional_again(site, format!("uni_hold_off(&{}->hold[\u{4}], {})", object, by))));
        }
        let a = self.fresh_name("a");
        let code = if place {
            format!("(*({{ __typeof__(&({})) {} = &({}); {}{}; }}))", code, a, code, inc, a)
        } else {
            format!("({{ __typeof__({}) {} = {}; {}{}; }})", code, a, code, inc, a)
        };
        (code, dec)
    }

    /// Before a statement: the views it uses must not have had their object changed.
    fn view_checks(&mut self, s: &Stmt) {
        self.use_checks = false;
        // A loop's condition is worked out again after its body.
        self.ran = matches!(s, Stmt::While { .. });
        if self.origins.is_empty() || self.origins.values().all(|o| o.guard.is_none() && o.outer.is_none()) {
            return;
        }
        let mut heads: Vec<&ir::Expr> = vec![];
        let mut span = None;
        match s {
            Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } => heads.push(init),
            Stmt::Discard(e) | Stmt::Expr(e) | Stmt::Assert(e, _) | Stmt::Return(Some(e)) => heads.push(e),
            Stmt::Assign { place, value, span: sp, .. } => {
                heads.push(value);
                if !matches!(place.kind, K::Local(_)) {
                    heads.push(place);
                }
                span = Some(*sp);
            }
            Stmt::If { cond: ir::Cond::Bool(e), .. } | Stmt::If { cond: ir::Cond::Some { opt: e, .. }, .. } | Stmt::While { cond: e, .. } => heads.push(e),
            Stmt::ForRange { lo, hi, .. } => {
                heads.push(lo);
                heads.push(hi);
            }
            Stmt::ForEach { seq, .. } | Stmt::ForSource { seq, .. } => heads.push(seq),
            Stmt::Match(m) => heads.push(&m.scrut),
            Stmt::Await { task, .. } => heads.push(task),
            _ => {}
        }
        let mut used: Vec<usize> = vec![];
        let mut runs = self.ran;
        for h in heads {
            ir::walk_expr(h, &mut |e| match e.kind {
                K::Local(id) => {
                    if !used.contains(&id) {
                        used.push(id);
                    }
                }
                K::Call(..) | K::CallValue(..) | K::IfaceCall(..) | K::DynCall(..) | K::CCall(..) | K::Builtin(..) | K::Iter(_) | K::Interp(_) | K::Await(_) => runs = true,
                _ => {}
            });
            span = span.or(Some(h.span));
        }
        let Some(span) = span else { return };
        for &id in &used {
            let checks = self.local_checks(id, span);
            if !checks.is_empty() {
                self.line(checks.trim_end());
                self.use_checks |= runs;
            }
        }
    }

    /// The checks of a view kept in a variable, if it points into a `shared mut` object:
    /// each place it depends on, outermost first, must not have changed.
    fn local_checks(&mut self, id: usize, span: Span) -> String {
        let Some(o) = self.origins.get(&id).cloned() else { return String::new() };
        let loc = self.loc(span);
        let mut out = String::new();
        for link in Self::links(&o) {
            let Origin { object, guard: Some((seen, f)), dynamic, region, .. } = link else { continue };
            if dynamic {
                out.push_str(&format!("if ({}) uni_view_check({}({}), {}, {}); ", object, f, object, seen, loc));
            } else {
                let check = self.optional(Site::Check { region, func: f.clone() }, format!("uni_view_check({}({}), {}, {})", f, object, seen, loc));
                out.push_str(&format!("{}; ", check));
            }
        }
        out
    }

    /// Whether `e` uses a view whose uses are checked (`use_checks`): it must then be worked
    /// out in order with what may change its object.
    fn uses_checked_view(&self, e: &ir::Expr) -> bool {
        if !self.use_checks {
            return false;
        }
        match &e.kind {
            K::Local(id) => self.origins.get(id).is_some_and(|o| o.guard.is_some() || o.outer.is_some()),
            _ => ir::children(e).into_iter().any(|c| self.uses_checked_view(c)),
        }
    }

    /// Generates operands so they run left to right, as Uni requires. C leaves the order of
    /// arguments and operands unspecified, so when two or more have side effects they are
    /// evaluated into temporaries first, in source order.
    fn operands(&mut self, items: &[(&ir::Expr, Pass)]) -> (String, Vec<String>) {
        self.operands_forced(items, false)
    }

    /// `operands` for the arguments of a call, or the values of a struct literal or variant,
    /// worked out in `order` (`ir::Order`): named ones as written. The values come back in
    /// the order of `items`. When the order is not that of `items` and one of them has an
    /// effect, every one is worked out into a temporary first, as C would otherwise be free
    /// to work them out in the order they are passed.
    fn operands_ordered(&mut self, items: &[(&ir::Expr, Pass)], order: &[usize]) -> (String, Vec<String>) {
        if order.is_empty() {
            return self.operands(items);
        }
        let ordered: Vec<(&ir::Expr, Pass)> = order.iter().map(|&i| items[i]).collect();
        let force = items.iter().any(|(e, _)| !is_simple(e));
        let (pre, xs) = self.operands_forced(&ordered, force);
        let mut back = vec![String::new(); items.len()];
        for (&i, x) in order.iter().zip(xs) {
            back[i] = x;
        }
        (pre, back)
    }

    fn operands_forced(&mut self, items: &[(&ir::Expr, Pass)], force: bool) -> (String, Vec<String>) {
        // A value moved out of a variable before an operand that may leave (`?`, `return`)
        // would be lost if that operand left: the move waits until the others have their
        // values, so the variable still holds it and is dropped on the way out.
        // Whether an operand after each one may leave, worked out once from the end.
        let mut leaves_after = vec![false; items.len()];
        for k in (0..items.len().saturating_sub(1)).rev() {
            leaves_after[k] = leaves_after[k + 1] || may_leave(items[k + 1].0);
        }
        let moves_wait = items.iter().enumerate().any(|(k, (e, p))| *p == Pass::Value && matches!(e.kind, K::Move(_)) && leaves_after[k]);
        let hoist = force || moves_wait || moves_read(items) || needs_order(items.iter().map(|(e, _)| *e)) || items.iter().filter(|(e, _)| !is_simple(e) || self.uses_checked_view(e)).count() >= 2;
        let mut prelude = String::new();
        let mut out = vec![];
        for (k, (e, p)) in items.iter().enumerate() {
            if moves_wait && *p == Pass::Value && matches!(e.kind, K::Move(_)) {
                out.push(self.expr(e));
                continue;
            }
            // A new owned value waiting for the operands after it is held in a statement
            // temporary, so that a `?` or `return` in a later operand drops it. Using it
            // takes it out of the temporary.
            if hoist && *p == Pass::Value && leaves_after[k] && self.fresh(e) && !self.temps.is_empty() {
                let t = self.add_temp(&e.ty, true);
                let ct = self.c_type(&e.ty);
                let v = self.expr(e);
                prelude.push_str(&format!("{} = {}; ", t, v));
                let m = self.fresh_name("m");
                out.push(format!("({{ {} {} = {}; {} = ({}){{0}}; {}; }})", ct, m, t, t, ct, m));
                continue;
            }
            let v = match p {
                Pass::Value => self.expr(e),
                Pass::Borrow => self.borrow(e),
                Pass::Addr => self.addr_arg(e),
                Pass::Change => self.mut_arg(e),
            };
            if hoist && !matches!(e.ty, Ty::Never | Ty::Void | Ty::Poison) {
                let mut t = self.c_type(&e.ty);
                if matches!(p, Pass::Addr | Pass::Change) {
                    t.push_str(" *");
                }
                let n = self.fresh_name("h");
                prelude.push_str(&format!("{} {} = {}; ", t, n, v));
                out.push(n);
            } else {
                out.push(v);
            }
        }
        (prelude, out)
    }

    fn early_return(&mut self, value: Option<String>) -> String {
        let ret = self.f.unwrap().ret.clone();
        let mut code = vec![];
        if self.async_mode {
            if let Some(v) = &value {
                code.push(format!("F->result = {};", v));
            }
            code.extend(self.cleanup(Exit::Return));
            code.push("return 1;".into());
            return code.join(" ");
        }
        let r = self.fresh_name("ret");
        if let Some(v) = &value {
            let rt = self.c_type(&ret);
            code.push(format!("{} {} = {};", rt, r, v));
        }
        code.extend(self.cleanup(Exit::Return));
        code.push(if value.is_some() { format!("return {};", r) } else { "return;".into() });
        code.join(" ")
    }

    fn expr(&mut self, e: &ir::Expr) -> String {
        if !self.late_parts.is_empty() {
            let key = e as *const ir::Expr as usize;
            if let Some(i) = self.late_parts.iter().position(|(p, _)| *p == key) {
                let (_, region) = self.late_parts.remove(i);
                let code = self.expr(e);
                let (code, dec) = self.late_hold(e, &code, is_lvalue(self.p, e), region, false, true);
                self.late_after.push_str(&dec);
                return code;
            }
        }
        if !self.use_checks {
            return self.expr_kind(e);
        }
        // What runs code may change a `shared mut` object: a view used after it is checked.
        let code = self.expr_kind(e);
        if matches!(e.kind, K::Call(..) | K::CallValue(..) | K::IfaceCall(..) | K::DynCall(..) | K::CCall(..) | K::Builtin(..) | K::Iter(_) | K::Interp(_)) {
            self.ran = true;
        }
        code
    }

    fn expr_kind(&mut self, e: &ir::Expr) -> String {
        let span = e.span;
        match &e.kind {
            K::Int(v) => match &e.ty {
                Ty::Int(k) => int_lit(*v, *k),
                _ => v.to_string(),
            },
            K::Float(s) => {
                let mut s = s.clone();
                if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                    s.push_str(".0");
                }
                if e.ty == Ty::F32 {
                    s.push('f');
                }
                format!("({})", s)
            }
            K::Bool(b) => if *b { "true".into() } else { "false".into() },
            K::Char(c) => format!("((uint32_t){})", c),
            K::StrLit(s) => format!("UNI_STR({}, {})", c_string(s.as_bytes()), s.len()),
            K::StringLit(s) => format!("UNI_STRING({}, {})", c_string(s.as_bytes()), s.len()),
            K::Interp(parts) => {
                // The text so far is a statement temporary while a part may leave the
                // statement (`?`), which then drops it. The value is taken out of it.
                let leaves = !self.temps.is_empty() && parts.iter().any(|p| matches!(p, ir::IPart::Expr(x, _) if may_leave(x)));
                let s = if leaves { self.add_temp(&Ty::String, true) } else { self.fresh_name("s") };
                let o = self.fresh_name("o");
                let mut code = if leaves { format!("uni_out {} = uni_out_string(&{}); ", o, s) } else { format!("uni_String {} = {{0}}; uni_out {} = uni_out_string(&{}); ", s, o, s) };
                for p in parts {
                    code.push_str(&self.write_part(&format!("&{}", o), p));
                    code.push(' ');
                }
                if leaves {
                    let r = self.fresh_name("r");
                    return format!("({{ {}uni_String {} = {}; {} = (uni_String){{0}}; {}; }})", code, r, s, s, r);
                }
                format!("({{ {}{}; }})", code, s)
            }
            K::Local(id) => {
                let r = self.local_ref(*id);
                if self.use_checks && self.ran {
                    let checks = self.local_checks(*id, span);
                    if !checks.is_empty() {
                        return format!("(*({{ {}&{}; }}))", checks, r);
                    }
                }
                r
            }
            K::MathConst(c) => format!("UNI_{}", c),
            K::Field(b, i) => {
                let base = self.borrow(b);
                let name = match &b.ty {
                    Ty::Struct(id) => field_name(&self.p.structs[*id].fields[*i].name),
                    // A C struct's field, by its own C name.
                    Ty::CNamed(n) => {
                        let name = self.p.c_records[n][*i].0.clone();
                        if let Ty::CFn(..) = e.ty {
                            // A function pointer, read or assigned as the type Uni gives it,
                            // which may lack the `const`s of the header's.
                            let ct = self.c_type(&e.ty);
                            if is_lvalue(self.p, b) {
                                return format!("(*({} *)&{}.{})", ct, base, name);
                            }
                            return format!("(({}){}.{})", ct, base, name);
                        }
                        name
                    }
                    _ => format!("f{}", i),
                };
                format!("{}.{}", base, name)
            }
            K::ErrorMessage(b) => format!("{}.message", self.borrow(b)),
            K::TupleField(b, i) => format!("{}.f{}", self.borrow(b), i),
            K::Len(b) => match &b.ty {
                Ty::Array(_, n) => {
                    if is_lvalue(self.p, b) {
                        format!("INT64_C({})", n)
                    } else {
                        let v = self.borrow(b);
                        format!("((void)({}), INT64_C({}))", v, n)
                    }
                }
                Ty::Map(..) | Ty::Set(_) => format!("{}.c.len", self.borrow(b)),
                _ => format!("{}.len", self.borrow(b)),
            },
            K::Index(b, i) => self.in_order_modes(&[(b, ParamMode::Read), (i, ParamMode::Read)], &e.ty, span, true, |g| g.index(b, i, span)),
            K::SliceRange(b, lo, hi, inclusive) => self.slice_range(b, lo, hi, *inclusive, span, &e.ty),
            K::Call(fid, _, args, order) => {
                let f = &self.p.fns[*fid];
                let items: Vec<(&ir::Expr, Pass)> = args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let by_ref = f.params.get(i).map(|&p| f.locals[p].by_ref).unwrap_or(false);
                        let pass = match a.mode {
                            ParamMode::Mut => Pass::Change,
                            ParamMode::Own => Pass::Value,
                            ParamMode::Read if by_ref => Pass::Addr,
                            ParamMode::Read => Pass::Borrow,
                        };
                        (&a.expr, pass)
                    })
                    .collect();
                // What the call is given of a `shared mut` object is held while it runs. An
                // async function's task has copies of what it is given.
                let given: Vec<(&ir::Expr, ParamMode)> = if f.is_async { vec![] } else { args.iter().map(|a| (&a.expr, a.mode)).collect() };
                let (before, mut after, region) = self.call_guards(&given, span);
                self.note(|r| r.calls.push(*fid));
                let (prelude, mut out) = self.operands_ordered(&items, order);
                after.push_str(&self.late_holds(&given, &mut out, region));
                if let Some(r) = region {
                    self.close_region(r);
                }
                let call = format!("{}({})", f.c_name, out.join(", "));
                if !after.is_empty() {
                    let r = self.fresh_name("cr");
                    return if f.ret_ref {
                        let rt = self.c_type(&e.ty);
                        format!("(*({{ {}{}{} *{} = {}; {}{}; }}))", before, prelude, rt, r, call, after, r)
                    } else if matches!(e.ty, Ty::Void | Ty::Never) {
                        format!("({{ {}{}{}; {}}})", before, prelude, call, after)
                    } else {
                        let rt = self.c_type(&e.ty);
                        format!("({{ {}{}{} {} = {}; {}{}; }})", before, prelude, rt, r, call, after, r)
                    };
                }
                if f.ret_ref {
                    if prelude.is_empty() {
                        format!("(*{})", call)
                    } else {
                        format!("(*({{ {}{}; }}))", prelude, call)
                    }
                } else {
                    wrap(prelude, call)
                }
            }
            K::Builtin(b, args) => self.builtin(*b, args, &e.ty, span),
            K::Unary(op, x) => {
                let v = self.expr(x);
                match (op, &x.ty) {
                    (UnOp::Neg, Ty::Int(k)) => {
                        if self.debug() {
                            format!("uni_neg_{}({}, {})", k.name(), v, self.loc(span))
                        } else {
                            format!("(({})(-{}))", k.c_name(), v)
                        }
                    }
                    (UnOp::Neg, _) => format!("(-{})", v),
                    (UnOp::Not, _) => format!("(!{})", v),
                    (UnOp::BitNot, Ty::Int(k)) => format!("(({})~{})", k.c_name(), v),
                    _ => v,
                }
            }
            K::Binary(op, a, b) if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => self.in_order(&[a, b], &e.ty, span, |g| g.binary(*op, a, b, span)),
            K::Binary(op, a, b) => self.binary(*op, a, b, span),
            K::Cast(x) => self.cast(x, &e.ty, span),
            K::Coerce(c, x) => self.coerce(*c, x, &e.ty),
            K::Move(inner) => {
                let ct = self.c_type(&e.ty);
                let pl = self.place(inner);
                let m = self.fresh_name("mv");
                format!("({{ {} {} = {}; {} = ({}){{0}}; {}; }})", ct, m, pl, pl, ct, m)
            }
            K::TryErr => self.try_err.clone().unwrap_or_default(),
            K::Try(inner, conv) => {
                let it = self.c_type(&inner.ty);
                let v = self.expr(inner);
                let r = self.fresh_name("r");
                let ret = self.f.unwrap().ret.clone();
                let rt = self.c_type(&ret);
                match &inner.ty {
                    Ty::Option(_) => {
                        let (has, val) = self.opt_parts(&inner.ty, &r);
                        let none = if ret.is_nullable_ptr_option() { "NULL".to_string() } else { format!("({}){{0}}", rt) };
                        let ex = self.early_return(Some(none));
                        format!("({{ {} {} = {}; if (!{}) {{ {} }} {}; }})", it, r, v, has, ex, val)
                    }
                    _ => {
                        // A conversion makes the function's error from this one, which is
                        // dropped after it unless the conversion took it.
                        let (pre, err) = match conv {
                            Some(c) => {
                                let et = match &ret {
                                    Ty::Result(_, e) => (**e).clone(),
                                    _ => Ty::Poison,
                                };
                                let ect = self.c_type(&et);
                                let saved = self.try_err.replace(format!("{}.err", r));
                                let cv = self.expr(c);
                                self.try_err = saved;
                                let ce = self.fresh_name("e");
                                let from = match &inner.ty {
                                    Ty::Result(_, e) => (**e).clone(),
                                    _ => Ty::Poison,
                                };
                                let drop = self.drop_stmt(&from, &format!("&{}.err", r));
                                (format!("{} {} = {}; {} ", ect, ce, cv, drop), ce)
                            }
                            None => (String::new(), format!("{}.err", r)),
                        };
                        let ex = self.early_return(Some(format!("({}){{ .is_err = true, .err = {} }}", rt, err)));
                        let ex = format!("{}{}", pre, ex);
                        let val = if e.ty == Ty::Void { "(void)0".to_string() } else { format!("{}.ok", r) };
                        // The error path is marked unlikely: without that, each `?` halves how
                        // often the C compiler thinks the code after it runs, and after a few
                        // it stops inlining there.
                        format!("({{ {} {} = {}; if (__builtin_expect({}.is_err, 0)) {{ {} }} {}; }})", it, r, v, r, ex, val)
                    }
                }
            }
            K::Unwrap(inner) => {
                let ot = self.c_type(&inner.ty);
                let ptr = inner.ty.is_nullable_ptr_option();
                // `!` on `None` stops the program in every build.
                if is_lvalue(self.p, inner) {
                    let pl = self.expr(inner);
                    let u = self.fresh_name("u");
                    let (test, val) = if ptr { (format!("*{}", u), u.clone()) } else { (format!("{}->has", u), format!("&{}->value", u)) };
                    format!("(*({{ {} *{} = &{}; if (__builtin_expect(!({}), 0)) uni_trap({}, \"unwrapped `None` with `!`\"); {}; }}))", ot, u, pl, test, self.loc(span), val)
                } else {
                    let v = self.expr(inner);
                    let u = self.fresh_name("u");
                    let (has, val) = self.opt_parts(&inner.ty, &u);
                    let check = format!("if (__builtin_expect(!{}, 0)) uni_trap({}, \"unwrapped `None` with `!`\"); ", has, self.loc(span));
                    format!("({{ {} {} = {}; {}{}; }})", ot, u, v, check, val)
                }
            }
            K::Coalesce(a, b, borrow) => {
                let at = self.c_type(&a.ty);
                let rt = self.c_type(&e.ty);
                let c = self.fresh_name("c");
                let v = self.fresh_name("v");
                if *borrow && b.ty == Ty::Never {
                    let la = self.lvalue(a);
                    let (has, val) = self.opt_parts(&a.ty, &format!("(*{})", c));
                    let vb = self.expr(b);
                    format!("(*({{ {} *{} = &{}; if (!({})) {{ (void)({}); }} &{}; }}))", at, c, la, has, vb, val)
                } else if *borrow {
                    let la = self.lvalue(a);
                    let (has, val) = self.opt_parts(&a.ty, &format!("(*{})", c));
                    // the fallback is generated in its own buffer so its temporaries are conditional
                    let lb = self.lvalue(b);
                    format!("(*({{ {} *{} = &{}; {} *{}; if ({}) {} = &{}; else {} = &{}; {}; }}))", at, c, la, rt, v, has, v, val, v, lb, v)
                } else {
                    let va = self.expr(a);
                    let (has, val) = self.opt_parts(&a.ty, &c);
                    // The error is ours to drop only when `a` made the result: a result read
                    // from a place (`r ?? 0`, with `r` a binding) is still its owner's, which
                    // drops it, error and all.
                    let drop_err = match &a.ty {
                        Ty::Result(_, err) if self.fresh(a) => self.drop_stmt(&err.clone(), &format!("&{}.err", c)),
                        _ => String::new(),
                    };
                    let vb = self.expr(b);
                    if e.ty == Ty::Void {
                        // `result ?? fallback` on a `Result<void>`: the fallback runs on an error.
                        return format!("({{ {} {} = {}; if (!({})) {{ {} (void)({}); }} }})", at, c, va, has, drop_err, vb);
                    }
                    if b.ty == Ty::Never {
                        // `opt ?? return x`: the fallback leaves, so only the value comes out.
                        return format!("({{ {} {} = {}; if (!({})) {{ {} (void)({}); }} {}; }})", at, c, va, has, drop_err, vb, val);
                    }
                    format!("({{ {} {} = {}; {} {}; if ({}) {} = {}; else {{ {} {} = {}; }} {}; }})", at, c, va, rt, v, has, v, val, drop_err, v, vb, v)
                }
            }
            K::If(c, a, b) => {
                let cv = self.expr(c);
                let cv = self.lock_scope(c, cv);
                let saved = std::mem::take(&mut self.out);
                let saved_ind = self.ind;
                self.ind = 0;
                let target = self.fresh_name("if");
                let has_value = e.ty != Ty::Never && e.ty != Ty::Void;
                self.assign_branch(if has_value { Some(&target) } else { None }, a);
                let then_code = std::mem::take(&mut self.out);
                self.assign_branch(if has_value { Some(&target) } else { None }, b);
                let else_code = std::mem::replace(&mut self.out, saved);
                self.ind = saved_ind;
                if has_value {
                    let rt = self.c_type(&e.ty);
                    format!("({{ {} {}; if ({}) {{ {} }} else {{ {} }} {}; }})", rt, target, cv, self.one_line(&then_code), self.one_line(&else_code), target)
                } else {
                    format!("({{ if ({}) {{ {} }} else {{ {} }} }})", cv, self.one_line(&then_code), self.one_line(&else_code))
                }
            }
            K::Match(m) => {
                let saved = std::mem::take(&mut self.out);
                let saved_ind = self.ind;
                self.ind = 0;
                let target = self.fresh_name("mr");
                let has_value = e.ty != Ty::Never && e.ty != Ty::Void;
                self.match_code(m, if has_value { Some(&target) } else { None });
                let code = std::mem::replace(&mut self.out, saved);
                self.ind = saved_ind;
                let code = if has_value {
                    let rt = self.c_type(&e.ty);
                    format!("({{ {} {}; {} {}; }})", rt, target, self.one_line(&code), target)
                } else {
                    format!("({{ {} }})", self.one_line(&code))
                };
                // A chain gives back what its start locked once it has its value, or, where
                // that is a view of what is locked, with the statement.
                if m.chain && !crate::check::is_view_type(&e.ty) {
                    self.lock_scope(&m.scrut, code)
                } else {
                    code
                }
            }
            K::Block(..) => {
                let saved = std::mem::take(&mut self.out);
                let saved_ind = self.ind;
                self.ind = 0;
                let target = self.fresh_name("b");
                let has_value = e.ty != Ty::Never && e.ty != Ty::Void;
                self.assign_branch(if has_value { Some(&target) } else { None }, e);
                let code = std::mem::replace(&mut self.out, saved);
                self.ind = saved_ind;
                if has_value {
                    let rt = self.c_type(&e.ty);
                    format!("({{ {} {}; {} {}; }})", rt, target, self.one_line(&code), target)
                } else {
                    format!("({{ {} }})", self.one_line(&code))
                }
            }
            K::StructLit(sid, vals, order) => {
                let ct = self.c_type(&e.ty);
                let s = &self.p.structs[*sid];
                let live = if s.has_drop() { vec![".uni_live = true".to_string()] } else { vec![] };
                if s.fields.is_empty() {
                    if !live.is_empty() {
                        return format!("(({}){{ {} }})", ct, live[0]);
                    }
                    return format!("(({}){{0}})", ct);
                }
                let items: Vec<(&ir::Expr, Pass)> = vals.iter().map(|v| (v, Pass::Value)).collect();
                let (pre, xs) = self.operands_ordered(&items, order);
                let mut parts: Vec<String> = s.fields.iter().zip(xs).map(|(f, x)| format!(".{} = {}", field_name(&f.name), x)).collect();
                parts.extend(live);
                wrap(pre, format!("(({}){{ {} }})", ct, parts.join(", ")))
            }
            K::Variant(eid, vi, vals, order) => {
                let en = &self.p.enums[*eid];
                let vname = &en.variants[*vi].name;
                if en.is_plain() {
                    return format!("{}_{}", en.name, vname);
                }
                let ct = self.c_type(&e.ty);
                let live = if en.has_drop() { ", .uni_live = true" } else { "" };
                if vals.is_empty() {
                    return format!("(({}){{ .tag = {}_{}{} }})", ct, en.name, vname, live);
                }
                let items: Vec<(&ir::Expr, Pass)> = vals.iter().map(|v| (v, Pass::Value)).collect();
                let (pre, xs) = self.operands_ordered(&items, order);
                let parts: Vec<String> = en.variants[*vi].fields.iter().zip(xs).map(|(f, x)| format!(".{} = {}", field_name(&f.name), x)).collect();
                wrap(pre, format!("(({}){{ .tag = {}_{}, .u.{} = {{ {} }}{} }})", ct, en.name, vname, vname, parts.join(", "), live))
            }
            K::Tuple(items) | K::Array(items) | K::ListLit(items) if items.len() > 1 && !self.in_parts => {
                let parts: Vec<&ir::Expr> = items.iter().collect();
                self.in_order(&parts, &e.ty, span, |g| {
                    g.in_parts = true;
                    g.expr(e)
                })
            }
            K::Tuple(items) => {
                self.in_parts = false;
                let ct = self.c_type(&e.ty);
                let its: Vec<(&ir::Expr, Pass)> = items.iter().map(|v| (v, Pass::Value)).collect();
                let (pre, vals) = self.operands(&its);
                wrap(pre, format!("(({}){{ {} }})", ct, vals.join(", ")))
            }
            K::Array(items) => {
                self.in_parts = false;
                let ct = self.c_type(&e.ty);
                let its: Vec<(&ir::Expr, Pass)> = items.iter().map(|v| (v, Pass::Value)).collect();
                let (pre, vals) = self.operands(&its);
                wrap(pre, format!("(({}){{ {{ {} }} }})", ct, vals.join(", ")))
            }
            K::ListLit(items) => {
                self.in_parts = false;
                let ct = self.c_type(&e.ty);
                let Ty::List(elem) = &e.ty else { unreachable!() };
                let et = self.c_type(elem);
                // While the elements are made, the list is a statement temporary that counts
                // them, so that a `?` or `return` in a later element frees the earlier ones.
                let held = !self.temps.is_empty() && items.iter().skip(1).any(may_leave);
                let l = if held { self.add_temp(&e.ty, true) } else { self.fresh_name("l") };
                let mut code = if held { format!("{} = ({}){{0}}; ", l, ct) } else { format!("{} {} = {{0}}; ", ct, l) };
                if !items.is_empty() {
                    code.push_str(&format!("{}.ptr = ({} *)uni_alloc(sizeof({}) * {}); {}.cap = {}; ", l, et, et, items.len(), l, items.len()));
                }
                for (i, it) in items.iter().enumerate() {
                    let v = self.expr(it);
                    code.push_str(&format!("{}.ptr[{}] = {}; ", l, i, v));
                    if held {
                        code.push_str(&format!("{}.len = {}; ", l, i + 1));
                    }
                }
                if held {
                    let m = self.fresh_name("m");
                    return format!("({{ {}{} {} = {}; {} = ({}){{0}}; {}; }})", code, ct, m, l, l, ct, m);
                }
                code.push_str(&format!("{}.len = {}; ", l, items.len()));
                format!("({{ {}{}; }})", code, l)
            }
            K::NoneLit => {
                if e.ty.is_nullable_ptr_option() {
                    "NULL".into()
                } else {
                    let ct = self.c_type(&e.ty);
                    format!("(({}){{0}})", ct)
                }
            }
            K::ErrorNew(msg) => {
                // `error("...")` goes through a cold function, which tells the C compiler that
                // the branch it is on is the unlikely one.
                let v = self.expr(msg);
                format!("uni_error_new({})", v)
            }
            K::DynCall(i, mi, args, order) => self.dyn_call(*i, *mi, args, order, &e.ty, span),
            K::Await(_) => unreachable!("`await` is lifted into statements by the checker"),
            K::Null => {
                let ct = self.c_type(&e.ty);
                format!("(({})0)", ct)
            }
            K::Empty => {
                let ct = self.c_type(&e.ty);
                format!("(({}){{0}})", ct)
            }
            K::CStr(text) => format!("((uint8_t *){})", c_string(text.as_bytes())),
            K::CValue(name) if matches!(e.ty, Ty::CFn(..)) => {
                self.c_names.insert(name.clone());
                // A C function as a pointer, of the type Uni gives it.
                let ct = self.c_type(&e.ty);
                format!("(({})&{})", ct, name)
            }
            K::CValue(name) => {
                self.c_names.insert(name.clone());
                format!("({})", name)
            }
            K::CFnRef(fid) => {
                let ct = self.c_type(&e.ty);
                let f = self.c_abi_fn(*fid);
                format!("(({})&{})", ct, f)
            }
            K::CCall(name, args) => {
                self.c_names.insert(name.clone());
                self.note(|r| r.any = true);
                let items: Vec<(&ir::Expr, Pass)> = args.iter().map(|a| (&a.expr, Pass::Borrow)).collect();
                let (prelude, mut out) = self.operands(&items);
                let spellings = self.p.c_fn_params.get(name).cloned().unwrap_or_default();
                for (i, (a, v)) in args.iter().zip(out.iter_mut()).enumerate() {
                    if !matches!(a.expr.ty, Ty::CFn(..)) {
                        continue;
                    }
                    // A Uni function given here is called through a C function of exactly the
                    // header's type, `const`s and `char`s included, so C's call is well defined.
                    if let (K::CFnRef(fid), Some(Some(spelling))) = (&a.expr.kind, spellings.get(i)) {
                        if let Some(f) = self.c_abi_fn_as(*fid, spelling) {
                            *v = f;
                            continue;
                        }
                    }
                    // Otherwise Uni's type lacks the header's `const`s, which C would not
                    // convert implicitly; through `void *` it does.
                    *v = format!("((void *)({}))", v);
                }
                wrap(prelude, format!("({})({})", name, out.join(", ")))
            }
            K::AddrOf(x) => format!("(&{})", self.lvalue(x)),
            K::Deref(x) => format!("(*{})", self.expr(x)),
            K::Closure(c) => {
                // Whoever is given the closure may run it.
                self.note(|r| r.calls.push(c.fid));
                self.closure_value(c, &e.ty)
            }
            K::SharedNew(v) => {
                let f = self.rc_helper("new", &v.ty);
                let x = self.expr(v);
                format!("{}({})", f, x)
            }
            K::WeakNew(h) => {
                let Ty::Shared(inner, _) = &h.ty else { unreachable!() };
                let inner = (**inner).clone();
                let f = self.rc_helper("weak", &inner);
                if self.fresh(h) {
                    // Nothing else holds this object, so it dies right away; the weak handle sees that.
                    let ht = self.c_type(&h.ty);
                    let v = self.expr(h);
                    let d = self.drop_stmt(&h.ty, "&_s");
                    return format!("({{ {} _s = {}; {} _w = {}(_s); {} _w; }})", ht, v, ht, f, d);
                }
                let x = self.borrow(h);
                format!("{}({})", f, x)
            }
            K::HandleCopy(h, _) if matches!(h.ty, Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_)) => {
                let f = match h.ty {
                    Ty::Mutex(_) => "uni_mutex_inc",
                    Ty::RwLock(_) => "uni_rwlock_inc",
                    Ty::Atomic(_) => "uni_atomic_inc",
                    _ => "uni_chan_inc",
                };
                let x = self.borrow(h);
                format!("{}({})", f, x)
            }
            K::HandleCopy(h, _) => {
                let (op, inner) = match &h.ty {
                    Ty::Shared(i, _) => ("inc", i),
                    Ty::Weak(i, _) => ("weak", i),
                    _ => unreachable!(),
                };
                let f = self.rc_helper(op, &inner.clone());
                let x = self.borrow(h);
                format!("{}({})", f, x)
            }
            K::CallValue(f, args) => self.call_value(f, args, &e.ty, span),
            K::FnRef(fid, _) => {
                let w = self.fn_wrapper(*fid, &e.ty);
                let ft = self.c_type(&e.ty);
                format!("(({}){{ .call = {}, .env = NULL, .drop = NULL }})", ft, w)
            }
            K::Iter(l) => self.iter_loop(l, &e.ty),
            K::IfaceCall(..) => unreachable!("interface calls are resolved by monomorphization"),
            K::Hoisted(v, is_ptr, _) => if *is_ptr { format!("(*{})", v) } else { v.clone() },
            K::Range(..) | K::Poison => "0".into(),
        }
    }

    fn write_part(&mut self, o: &str, p: &ir::IPart) -> String {
        match p {
            ir::IPart::Lit(s) => Gen::lit_write(o, s),
            ir::IPart::Expr(e, spec) => {
                let v = self.borrow(e);
                self.write_value(o, &e.ty, &v, spec.as_ref())
            }
        }
    }

    fn write_value(&mut self, o: &str, t: &Ty, v: &str, spec: Option<&FmtSpec>) -> String {
        let Some(spec) = spec else { return self.fmt_stmt(t, o, v, "false") };
        let target = if spec.width.is_some() { "&_po".to_string() } else { o.to_string() };
        let core = if let Some(p) = spec.precision {
            format!("uni_fmt_fixed({}, (double)({}), {});", target, v, p)
        } else if spec.hex {
            let mask = match t {
                Ty::Int(k) if k.bits() < 64 => format!(" & UINT64_C({})", (1u128 << k.bits()) - 1),
                _ => String::new(),
            };
            format!("uni_fmt_hex({}, (uint64_t)({}){});", target, v, mask)
        } else {
            self.fmt_stmt(t, &target, v, "false")
        };
        match spec.width {
            Some(w) => format!(
                "{{ uni_String _ps = {{0}}; uni_out _po = uni_out_string(&_ps); {} uni_write_padded({}, _ps, {}, {}, {}); uni_string_drop(&_ps); }}",
                core, o, w, spec.left, spec.zero
            ),
            None => core,
        }
    }

    fn index(&mut self, b: &ir::Expr, i: &ir::Expr, span: Span) -> String {
        if let Ty::Ptr(_) = &b.ty {
            let p = self.expr(b);
            let idx = self.expr(i);
            return format!("({})[{}]", p, idx);
        }
        if let Ty::Map(..) = &b.ty {
            let f = self.map_helper(&b.ty.clone(), "at");
            let m = self.lvalue(b);
            let k = self.borrow(i);
            return format!("(*{}(&{}, {}, {}))", f, m, k, self.loc(span));
        }
        // Every build checks the index, but a release build leaves out the check of
        // `get_unchecked` (section 14).
        let check = !(self.opts.release && matches!(i.kind, K::Coerce(Coerce::Unchecked, _)));
        let idx = self.expr(i);
        // An array of literals, as a constant's table, is read where it is kept.
        if let (K::Array(_), Ty::Array(_, n)) = (&b.kind, &b.ty) {
            if crate::check::is_static_data(b) {
                let k = self.static_array(b);
                if !check {
                    return format!("({}->a[{}])", k, idx);
                }
                return format!("({}->a[uni_check_index({}, INT64_C({}), {})])", k, idx, n, self.loc(span));
            }
        }
        let arr = matches!(b.ty, Ty::Array(..));
        let field = if arr { "a" } else { "ptr" };
        // A byte written into a `String` whose text came from a literal (capacity 0, in
        // read-only memory and shared with every copy) goes into a copy of its own.
        if b.ty == Ty::String && self.string_write == b as *const ir::Expr as usize {
            self.string_write = 0;
            let lv = self.lvalue(b);
            let p = self.fresh_name("b");
            if !check {
                return format!("(*({{ uni_String *{} = uni_string_own(&{}); &{}->ptr[{}]; }}))", p, lv, p, idx);
            }
            return format!("(*({{ uni_String *{} = uni_string_own(&{}); &{}->ptr[uni_check_index({}, {}->len, {})]; }}))", p, lv, p, idx, p, self.loc(span));
        }
        // A base held once it is worked out (`in_order`) is worked out before the index.
        let late = self.late_parts.iter().any(|(p, _)| *p == b as *const ir::Expr as usize);
        if !self.debug() && !late {
            let base = if matches!(b.ty, Ty::Slice(_)) && !is_lvalue(self.p, b) && !self.fresh(b) { format!("({})", self.expr(b)) } else { self.borrow(b) };
            if !check {
                return format!("{}.{}[{}]", base, field, idx);
            }
            // A base that is a variable or a field of one is read twice, for its length and
            // for the element, which reads nothing more than once in C and keeps the access a
            // plain one the C compiler can see through.
            if plain_path(b) {
                let len = match &b.ty {
                    Ty::Array(_, n) => format!("INT64_C({})", n),
                    _ => format!("{}.len", base),
                };
                // Indexed by a loop's variable, with the loop's range tested once before it.
                if let (K::Local(x), K::Local(v)) = (&b.kind, &i.kind) {
                    if let Some((_, _, g)) = self.in_range.iter().rev().find(|(bx, bv, _)| bx == x && bv == v) {
                        return format!("{}.{}[uni_check_loop_index({}, {}, {}, {})]", base, field, idx, len, g, self.loc(span));
                    }
                }
                return format!("{}.{}[uni_check_index({}, {}, {})]", base, field, idx, len, self.loc(span));
            }
        }
        let bt = self.c_type(&b.ty);
        let lv = self.lvalue(b);
        let p = self.fresh_name("b");
        let len = match &b.ty {
            Ty::Array(_, n) => format!("INT64_C({})", n),
            _ => format!("{}->len", p),
        };
        if !check {
            return format!("(*({{ {} *{} = &{}; &{}->{}[{}]; }}))", bt, p, lv, p, field, idx);
        }
        format!("(*({{ {} *{} = &{}; &{}->{}[uni_check_index({}, {}, {})]; }}))", bt, p, lv, p, field, idx, len, self.loc(span))
    }

    fn slice_range(&mut self, b: &ir::Expr, lo: &ir::Expr, hi: &ir::Expr, inclusive: bool, span: Span, rt: &Ty) -> String {
        let l = self.expr(lo);
        let mut h = self.expr(hi);
        if inclusive {
            h = format!("(({}) + 1)", h);
        }
        let bt = self.c_type(&b.ty);
        let lv = self.lvalue(b);
        let p = self.fresh_name("b");
        let (ptr, len) = match &b.ty {
            Ty::Array(_, n) => (format!("{}->a", p), format!("INT64_C({})", n)),
            _ => (format!("{}->ptr", p), format!("{}->len", p)),
        };
        let ct = self.c_type(rt);
        let lo_n = self.fresh_name("lo");
        let hi_n = self.fresh_name("hi");
        // Checked in every build but for `get_unchecked` in a release build (section 14).
        let unchecked = self.opts.release && matches!(lo.kind, K::Coerce(Coerce::Unchecked, _));
        let check = if !unchecked { format!("uni_check_slice({}, {}, {}, {}); ", lo_n, hi_n, len, self.loc(span)) } else { String::new() };
        let cast = if *rt == Ty::Str { "(const uint8_t *)" } else { "" };
        format!(
            "({{ {} *{} = &{}; int64_t {} = {}, {} = {}; {}({}){{ {}UNI_PADD({}, {}), {} - {} }}; }})",
            bt, p, lv, lo_n, l, hi_n, h, check, ct, cast, ptr, lo_n, hi_n, lo_n
        )
    }

    fn arith(&mut self, op: BinOp, t: &Ty, a: &str, b: &str, span: Span) -> String {
        match t {
            Ty::Int(k) => {
                let ct = k.c_name();
                let name = k.name();
                let small = k.bits() < 32;
                let plain = |sym: &str| if small { format!("(({})({} {} {}))", ct, a, sym, b) } else { format!("({} {} {})", a, sym, b) };
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        if self.debug() {
                            let f = match op {
                                BinOp::Add => "add",
                                BinOp::Sub => "sub",
                                BinOp::Mul => "mul",
                                BinOp::Div => "div",
                                _ => "rem",
                            };
                            format!("uni_{}_{}({}, {}, {})", f, name, a, b, self.loc(span))
                        } else if matches!(op, BinOp::Div | BinOp::Rem) {
                            // Division by zero stops the program in a release build too, with the
                            // debug build's message: one test, which a constant divisor removes.
                            let f = if op == BinOp::Div { "rdiv" } else { "rrem" };
                            format!("uni_{}_{}({}, {}, {})", f, name, a, b, self.loc(span))
                        } else {
                            plain(op.text())
                        }
                    }
                    BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap => {
                        let sym = &op.text()[..1];
                        format!("(({})((uint64_t)({}) {} (uint64_t)({})))", ct, a, sym, b)
                    }
                    BinOp::Shl | BinOp::Shr => {
                        if self.debug() {
                            let f = if op == BinOp::Shl { "shl" } else { "shr" };
                            format!("uni_{}_{}({}, (int64_t)({}), {})", f, name, a, b, self.loc(span))
                        } else if op == BinOp::Shl {
                            // Bits shifted out are lost, as in a debug build; a signed `<<` in C
                            // is undefined for a negative value or one that overflows.
                            format!("(({})((uint64_t)({}) << ({})))", ct, a, b)
                        } else {
                            format!("(({})({} {} {}))", ct, a, op.text(), b)
                        }
                    }
                    BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => format!("(({})({} {} {}))", ct, a, op.text(), b),
                    _ => format!("({} {} {})", a, op.text(), b),
                }
            }
            Ty::F32 if op == BinOp::Rem => format!("fmodf({}, {})", a, b),
            Ty::F64 if op == BinOp::Rem => format!("fmod({}, {})", a, b),
            _ => format!("({} {} {})", a, op.text(), b),
        }
    }

    fn binary(&mut self, op: BinOp, a: &ir::Expr, b: &ir::Expr, span: Span) -> String {
        match op {
            BinOp::And | BinOp::Or => {
                let x = self.expr(a);
                let y = self.expr(b);
                format!("({} {} {})", x, op.text(), y)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let (pre, v) = self.operands(&[(a, Pass::Borrow), (b, Pass::Borrow)]);
                wrap(pre, self.compare(op, &a.ty, &v[0], &v[1]))
            }
            _ => {
                let (pre, v) = self.operands(&[(a, Pass::Value), (b, Pass::Value)]);
                let r = self.arith(op, &a.ty, &v[0], &v[1], span);
                wrap(pre, r)
            }
        }
    }

    /// Whether `a op b`, for two values of type `t`.
    fn compare(&mut self, op: BinOp, t: &Ty, a: &str, b: &str) -> String {
        match (op, t) {
            (BinOp::Eq, _) => self.eq_expr(t, a, b),
            (BinOp::Ne, _) => format!("(!{})", self.eq_expr(t, a, b)),
            (_, Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Char | Ty::Bool) => format!("({} {} {})", a, op.text(), b),
            (_, Ty::Enum(id)) if self.is_plain_enum(*id) => format!("({} {} {})", a, op.text(), b),
            _ => {
                let c = self.cmp_expr(t, a, b);
                format!("({} {} 0)", c, op.text())
            }
        }
    }

    fn cast(&mut self, x: &ir::Expr, to: &Ty, span: Span) -> String {
        let v = self.expr(x);
        let from = &x.ty;
        let ct = self.c_type(to);
        if from == to {
            return v;
        }
        if matches!(from, Ty::Ptr(_)) || matches!(to, Ty::Ptr(_)) {
            return format!("(({})(uintptr_t)({}))", ct, v);
        }
        if !self.debug() {
            return format!("(({})({}))", ct, v);
        }
        let cond = match (from, to) {
            (Ty::Int(f), Ty::Int(t)) => {
                let mut c = vec![];
                if t.min() > f.min() {
                    c.push(format!("v >= INT64_C({})", t.min()));
                }
                if t.max() < f.max() {
                    if f.signed() {
                        c.push(format!("v <= INT64_C({})", t.max()));
                    } else {
                        c.push(format!("v <= UINT64_C({})", t.max()));
                    }
                }
                c
            }
            (Ty::Char, Ty::Int(t)) => {
                if t.max() < u32::MAX as i128 {
                    vec![format!("v <= UINT64_C({})", t.max())]
                } else {
                    vec![]
                }
            }
            (Ty::Int(f), Ty::Char) => {
                let mut c = vec!["v <= 0x10FFFF".to_string(), "!(v >= 0xD800 && v <= 0xDFFF)".to_string()];
                if f.signed() {
                    c.insert(0, "v >= 0".into());
                }
                c
            }
            (Ty::F32 | Ty::F64, Ty::Int(t)) => {
                let lo = t.min() as f64;
                let hi = t.max() as f64 + 1.0;
                vec![format!("v >= {:.1}", lo), format!("v < {:.1}", hi)]
            }
            _ => vec![],
        };
        if cond.is_empty() {
            return format!("(({})({}))", ct, v);
        }
        let ft = self.c_type(from);
        let shown_to = match to {
            Ty::Int(k) => k.name().to_string(),
            Ty::Char => "char".into(),
            _ => "?".into(),
        };
        let (fmt, arg) = match from {
            Ty::F32 | Ty::F64 => ("%g", "(double)v"),
            Ty::Int(k) if k.signed() => ("%lld", "(long long)v"),
            _ => ("%llu", "(unsigned long long)v"),
        };
        format!(
            "({{ {} v = {}; if (!({})) uni_trap({}, \"{} does not fit in `{}`\", {}); ({})v; }})",
            ft,
            v,
            cond.join(" && "),
            self.loc(span),
            fmt,
            shown_to,
            arg,
            ct
        )
    }

    fn coerce(&mut self, c: Coerce, x: &ir::Expr, to: &Ty) -> String {
        match c {
            Coerce::Unchecked => self.expr(x),
            Coerce::Some => {
                let v = self.expr(x);
                if to.is_nullable_ptr_option() {
                    v
                } else {
                    let ct = self.c_type(to);
                    format!("(({}){{ .has = true, .value = {} }})", ct, v)
                }
            }
            Coerce::Ok => {
                let v = self.expr(x);
                let ct = self.c_type(to);
                if x.ty == Ty::Void {
                    // `Ok(f())` where `f` returns nothing: it is called, and the result holds
                    // no value (it was given one, in a field a `Result<void>` does not have).
                    return format!("({{ {}; ({}){{ .is_err = false }}; }})", v, ct);
                }
                format!("(({}){{ .is_err = false, .ok = {} }})", ct, v)
            }
            Coerce::Err => {
                let v = self.expr(x);
                let ct = self.c_type(to);
                format!("(({}){{ .is_err = true, .err = {} }})", ct, v)
            }
            Coerce::StrView => {
                let v = self.borrow(x);
                format!("uni_as_str({})", v)
            }
            Coerce::ListSlice => {
                let ct = self.c_type(to);
                let lv = self.lvalue(x);
                let p = self.fresh_name("l");
                let lt = self.c_type(&x.ty);
                format!("({{ {} *{} = &{}; ({}){{ {}->ptr, {}->len }}; }})", lt, p, lv, ct, p, p)
            }
            Coerce::ArraySlice => {
                let ct = self.c_type(to);
                let Ty::Array(elem, n) = &x.ty else { unreachable!() };
                // An array of literals (a constant's, as `NAMES`) is static data, so the slice
                // may outlive the statement and the function.
                if matches!(x.kind, K::Array(_)) && crate::check::is_static_data(x) {
                    let et = self.c_type(elem);
                    let k = self.static_array(x);
                    return format!("(({}){{ ({} *){}->a, {} }})", ct, et, k, n);
                }
                // A literal of owned elements is a temporary like any other, dropped after the
                // statement. Plain values are a temporary of the statement too: a compound
                // literal would end with the C block it is in, which is a branch's in
                // `f(if c { [1, 2] } else { [3] })`.
                if let (K::Array(items), false) = (&x.kind, self.owned(elem)) {
                    if self.temps.is_empty() {
                        let et = self.c_type(elem);
                        let vals: Vec<String> = items.iter().map(|i| self.expr(i)).collect();
                        return format!("(({}){{ ({}[]){{ {} }}, {} }})", ct, et, vals.join(", "), n);
                    }
                    let t = self.add_temp(&x.ty, false);
                    let v = self.expr(x);
                    return format!("(({}){{ ({{ {} = {}; {}.a; }}), {} }})", ct, t, v, t, n);
                }
                let lv = self.lvalue(x);
                format!("(({}){{ {}.a, {} }})", ct, lv, n)
            }
            Coerce::Views => {
                // `x` is a slice of owners; the views go in a statement temporary, which is
                // freed when the statement ends.
                let ct = self.c_type(to);
                let Ty::Slice(view) = to else { unreachable!() };
                let vt = self.c_type(view);
                let st = self.c_type(&x.ty);
                let sv = self.expr(x);
                let buf = self.add_temp(&Ty::List(view.clone()), true);
                let s = self.fresh_name("s");
                let i = self.fresh_name("i");
                format!(
                    "({{ {st} {s} = {sv}; {buf}.ptr = {s}.len ? ({vt} *)uni_alloc((size_t){s}.len * sizeof({vt})) : NULL; {buf}.len = {buf}.cap = {s}.len; for (int64_t {i} = 0; {i} < {s}.len; {i}++) {buf}.ptr[{i}] = ({vt}){{ {s}.ptr[{i}].ptr, {s}.ptr[{i}].len }}; ({ct}){{ {buf}.ptr, {s}.len }}; }})"
                )
            }
            Coerce::BoxDeref => {
                let v = self.borrow(x);
                format!("(*{})", v)
            }
            Coerce::SharedDeref => {
                let v = self.borrow(x);
                if !is_simple(x) && matches!(x.ty, Ty::Shared(_, true)) {
                    // Kept for the checks of views made through it (`shared_origin`).
                    let ct = self.c_type(&x.ty);
                    let n = self.fresh_name("gh");
                    let d = self.decl(&ct, &n, "0");
                    self.line(&d);
                    let n = self.lname(&n);
                    self.handle_vars.insert((x.span.lo, x.span.hi), n.clone());
                    return format!("({} = {})->value", n, v);
                }
                format!("({})->value", v)
            }
            Coerce::FnModes(owning) => self.fn_adapter(x, to, owning),
            Coerce::ToAny(i) => {
                let Ty::Boxed(inner) = &x.ty else { unreachable!() };
                let vt = self.vtable(inner, i);
                let bt = self.c_type(to);
                let v = self.expr(x);
                format!("(({}){{ .data = (void *)({}), .vt = &{} }})", bt, v, vt)
            }
        }
    }

    /// A `fn` value of type `to` that calls `x`, whose type gives some of the parameters that
    /// `to` takes as `mut` or `own` read-only: it reads the place it is given, and drops a
    /// value it is given once `x` returns. It holds a copy of `x`, which it frees when it is
    /// dropped, with `x`'s data when it owns `x`.
    fn fn_adapter(&mut self, x: &ir::Expr, to: &Ty, owning: bool) -> String {
        let (Ty::Fn(_, _, from_m), Ty::Fn(ps, r, to_m)) = (&x.ty, to) else { unreachable!() };
        let (from_m, to_m) = (*from_m, *to_m);
        let fct = self.c_type(&x.ty);
        let tct = self.c_type(to);
        let key = format!("{}_{}", self.mangle(&x.ty), to_m.mangle());
        let call = format!("uni_fnadapt_{}", key);
        let rt = self.c_type(r);
        let mut params = vec!["void *p".to_string()];
        let mut args = vec!["f->env".to_string()];
        let mut drops = String::new();
        for (i, t) in ps.iter().enumerate() {
            let ct = self.c_type(t);
            let a = format!("a{}", i);
            match (to_m.get(i), from_m.get(i)) {
                (ParamMode::Mut, ParamMode::Mut) => {
                    params.push(format!("{} *{}", ct, a));
                    args.push(a);
                }
                (ParamMode::Mut, _) => {
                    params.push(format!("{} *{}", ct, a));
                    args.push(format!("(*{})", a));
                }
                (ParamMode::Own, ParamMode::Read) => {
                    params.push(format!("{} {}", ct, a));
                    if self.owned(t) {
                        drops.push_str(&format!("    {}\n", self.drop_stmt(t, &format!("&{}", a))));
                    }
                    args.push(a);
                }
                _ => {
                    params.push(format!("{} {}", ct, a));
                    args.push(a);
                }
            }
        }
        let invoke = format!("f->call({})", args.join(", "));
        let body = if matches!(**r, Ty::Void | Ty::Never) {
            format!("    {} *f = p;\n    {};\n{}", fct, invoke, drops)
        } else {
            format!("    {} *f = p;\n    {} r = {};\n{}    return r;\n", fct, rt, invoke, drops)
        };
        let fct2 = fct.clone();
        self.helper(&call, format!("static {} {}({})", rt, call, params.join(", ")), move |_| body);
        let drop = format!("uni_fnadapt_drop{}_{}", if owning { "_own" } else { "" }, self.mangle(&x.ty));
        let drop_body = if owning {
            format!("    {} *f = p;\n    if (f->drop) f->drop(f->env);\n    free(p);\n", fct2)
        } else {
            "    free(p);\n".to_string()
        };
        self.helper(&drop, format!("static void {}(void *p)", drop), move |_| drop_body);
        let v = if owning { self.expr(x) } else { self.borrow(x) };
        let e = self.fresh_name("fa");
        format!("({{ {} *{} = uni_alloc(sizeof *{}); *{} = {}; ({}){{ .call = {}, .env = {}, .drop = {} }}; }})", fct, e, e, e, v, tct, call, e, drop)
    }

    /// An array of literals, as a constant's table, kept once in the C as static data in a
    /// function that gives its address: indexing it reads the element where it is, instead of
    /// copying the whole array into a temporary at each use, and a table used in many places is
    /// written out once.
    fn static_array(&mut self, e: &ir::Expr) -> String {
        let at = self.c_type(&e.ty);
        let init = self.static_init(e);
        let mut h = crate::sha256::Sha256::new();
        h.update(at.as_bytes());
        h.update(init.as_bytes());
        let name = format!("uni_static_{}", &h.hex()[..16]);
        let proto = format!("static const {} *{}(void)", at, name);
        self.helper(&name, proto, move |_| format!("    static const {} k = {};\n    return &k;\n", at, init));
        format!("{}()", name)
    }

    /// The C initializer of a value for which `is_static_data` holds.
    fn static_init(&mut self, e: &ir::Expr) -> String {
        match &e.kind {
            // Plain numbers keep a large table's C short; 64-bit ones keep their suffix.
            K::Int(n) if matches!(e.ty, Ty::Int(k) if k.bits() <= 32) => n.to_string(),
            K::StrLit(s) => format!("{{ (const uint8_t *){}, {} }}", c_string(s.as_bytes()), s.len()),
            K::Unary(UnOp::Neg, x) => format!("(-{})", self.expr(x)),
            K::Tuple(items) => {
                let parts: Vec<String> = items.iter().map(|i| self.static_init(i)).collect();
                format!("{{ {} }}", parts.join(", "))
            }
            K::Array(items) => {
                let parts: Vec<String> = items.iter().map(|i| self.static_init(i)).collect();
                format!("{{ {{ {} }} }}", parts.join(", "))
            }
            _ => self.expr(e),
        }
    }

    fn list_helper(&mut self, list: &Ty, op: &str) -> String {
        let Ty::List(elem) = list else { unreachable!() };
        let elem = (**elem).clone();
        let lt = self.c_type(list);
        let et = self.c_type(&elem);
        let name = format!("uni_{}_{}", self.mangle(list), op);
        match op {
            "push" => self.helper(&name, format!("static inline void {}({} *l, {} v)", name, lt, et), |_| {
                "    if (l->len == l->cap) uni_grow((void **)&l->ptr, &l->cap, l->len + 1, sizeof *l->ptr);\n    l->ptr[l->len++] = v;\n".into()
            }),
            "pop" => {
                let ot = Ty::Option(Box::new(elem.clone()));
                let oc = self.c_type(&ot);
                let ptr = ot.is_nullable_ptr_option();
                self.helper(&name, format!("static {} {}({} *l)", oc, name, lt), move |_| {
                    if ptr {
                        "    if (l->len == 0) return NULL;\n    return l->ptr[--l->len];\n".into()
                    } else {
                        format!("    {} r = {{0}};\n    if (l->len) {{ r.has = true; r.value = l->ptr[--l->len]; }}\n    return r;\n", oc)
                    }
                })
            }
            "with_capacity" => self.helper(&name, format!("static {} {}(int64_t n)", lt, name), move |_| {
                format!("    {} l = {{0}};\n    if (n > 0) {{ l.ptr = uni_alloc_n(n, sizeof *l.ptr); l.cap = n; }}\n    return l;\n", lt)
            }),
            "zeroed" => {
                let lt2 = lt.clone();
                self.helper(&name, format!("static {} {}(int64_t n)", lt, name), move |_| {
                    format!("    {} l = {{0}};\n    if (n > 0) {{ l.ptr = uni_alloc_zeroed((size_t)n, sizeof *l.ptr); l.len = n; l.cap = n; }}\n    return l;\n", lt2)
                })
            }
            "filled" => {
                let lt2 = lt.clone();
                // Owned values are copied for every element but the last, which takes the value itself.
                let fill = if self.owned(&elem) {
                    let c = self.copy_expr(&elem, "v");
                    let d = self.drop_stmt(&elem, "&v");
                    format!("    for (int64_t i = 0; i + 1 < n; i++) l.ptr[i] = {};\n    if (n > 0) l.ptr[n - 1] = v; else {{ {} }}\n", c, d)
                } else {
                    "    for (int64_t i = 0; i < n; i++) l.ptr[i] = v;\n".to_string()
                };
                self.helper(&name, format!("static {} {}({} v, int64_t n)", lt, name, et), move |_| {
                    format!("    {} l = {{0}};\n    if (n > 0) {{ l.ptr = uni_alloc_n(n, sizeof *l.ptr); l.len = n; l.cap = n; }}\n{}    return l;\n", lt2, fill)
                })
            }
            "clear" => {
                let d = self.drop_stmt(&elem, "&l->ptr[i]");
                self.helper(&name, format!("static void {}({} *l)", name, lt), move |_| {
                    format!("    for (int64_t i = 0; i < l->len; i++) {{ {} }}\n    l->len = 0;\n", d)
                })
            }
            "truncate" => {
                let d = self.drop_stmt(&elem, "&l->ptr[i]");
                self.helper(&name, format!("static void {}({} *l, int64_t n)", name, lt), move |_| {
                    format!("    if (n < 0) n = 0;\n    for (int64_t i = n; i < l->len; i++) {{ {} }}\n    if (n < l->len) l->len = n;\n", d)
                })
            }
            "reverse" => self.helper(&name, format!("static void {}({} *l)", name, lt), move |_| {
                format!("    for (int64_t i = 0, j = l->len - 1; i < j; i++, j--) {{ {} t = l->ptr[i]; l->ptr[i] = l->ptr[j]; l->ptr[j] = t; }}\n", et)
            }),
            "swap" => self.helper(&name, format!("static void {}({} *l, int64_t i, int64_t j, int line, int col)", name, lt), move |_| {
                format!("    uni_check_index(i, l->len, line, col);\n    uni_check_index(j, l->len, line, col);\n    {} t = l->ptr[i]; l->ptr[i] = l->ptr[j]; l->ptr[j] = t;\n", et)
            }),
            "insert" => self.helper(&name, format!("static void {}({} *l, int64_t i, {} v, int line, int col)", name, lt, et), move |_| {
                let chk = "    if (__builtin_expect((uint64_t)i > (uint64_t)l->len, 0)) uni_trap(line, col, \"insert position %lld is out of bounds for length %lld\", (long long)i, (long long)l->len);\n";
                format!("{}    if (l->len == l->cap) uni_grow((void **)&l->ptr, &l->cap, l->len + 1, sizeof *l->ptr);\n    memmove(&l->ptr[i + 1], &l->ptr[i], sizeof *l->ptr * (size_t)(l->len - i));\n    l->ptr[i] = v;\n    l->len++;\n", chk)
            }),
            "remove" => self.helper(&name, format!("static {} {}({} *l, int64_t i, int line, int col)", et, name, lt), move |_| {
                let chk = "    uni_check_index(i, l->len, line, col);\n";
                format!("{}    {} v = l->ptr[i];\n    memmove(&l->ptr[i], &l->ptr[i + 1], sizeof *l->ptr * (size_t)(l->len - i - 1));\n    l->len--;\n    return v;\n", chk, et)
            }),
            "sort_by" => {
                let ft = self.c_type(&Ty::Fn(vec![elem.clone(), elem.clone()], Box::new(Ty::Bool), crate::types::Modes::READ));
                self.helper(&name, format!("static void {}({} *l, {} less)", name, lt, ft), move |_| {
                    format!(
                        "    if (l->len < 2) return;\n    {et} *tmp = uni_alloc(sizeof *tmp * (size_t)l->len);\n    for (int64_t w = 1; w < l->len; w *= 2) {{\n        for (int64_t lo = 0; lo < l->len; lo += 2 * w) {{\n            int64_t mid = lo + w < l->len ? lo + w : l->len, hi = lo + 2 * w < l->len ? lo + 2 * w : l->len;\n            int64_t i = lo, j = mid, k = lo;\n            while (i < mid && j < hi) tmp[k++] = less.call(less.env, l->ptr[j], l->ptr[i]) ? l->ptr[j++] : l->ptr[i++];\n            while (i < mid) tmp[k++] = l->ptr[i++];\n            while (j < hi) tmp[k++] = l->ptr[j++];\n        }}\n        memcpy(l->ptr, tmp, sizeof *tmp * (size_t)l->len);\n    }}\n    free(tmp);\n",
                        et = et
                    )
                })
            }
            "retain" => {
                let ft = self.c_type(&Ty::Fn(vec![elem.clone()], Box::new(Ty::Bool), crate::types::Modes::READ));
                if !self.owned(&elem) {
                    return self.helper(&name, format!("static void {}({} *l, {} keep)", name, lt, ft), move |_| {
                        "    int64_t w = 0;\n    for (int64_t i = 0; i < l->len; i++) {\n        if (keep.call(keep.env, l->ptr[i])) l->ptr[w++] = l->ptr[i];\n    }\n    l->len = w;\n".to_string()
                    });
                }
                // The elements kept are swapped forward, and the others dropped once `keep` has
                // seen them all: a panic in `keep` that fails only a request (`uni_contain`)
                // leaves every element in the list once.
                let d = self.drop_stmt(&elem, "&l->ptr[i]");
                self.helper(&name, format!("static void {}({} *l, {} keep)", name, lt, ft), move |_| {
                    format!(
                        "    int64_t w = 0;\n    for (int64_t i = 0; i < l->len; i++) {{\n        if (!keep.call(keep.env, l->ptr[i])) continue;\n        if (w != i) {{ {et} x = l->ptr[w]; l->ptr[w] = l->ptr[i]; l->ptr[i] = x; }}\n        w++;\n    }}\n    for (int64_t i = w; i < l->len; i++) {{ {d} }}\n    l->len = w;\n",
                        et = et,
                        d = d
                    )
                })
            }
            "sort" => {
                let cmp_name = format!("uni_cmp_{}", self.mangle(&elem));
                let c = self.cmp_expr(&elem, "x", "y");
                let cmp_body = format!("    {} x = *(const {} *)a, y = *(const {} *)b;\n    return {};\n", et, et, et, c);
                let cmp = self.helper(&cmp_name, format!("static int {}(const void *a, const void *b)", cmp_name), move |_| cmp_body);
                let _ = cmp;
                // A merge sort written out for the element type, so comparisons are inlined:
                // short runs by insertion, then merged back and forth between two buffers.
                // Equal elements keep their order.
                let less = if elem.is_numeric() || matches!(elem, Ty::Char | Ty::Bool) { "((Y) < (X))".to_string() } else { format!("({} < 0)", self.cmp_expr(&elem, "(Y)", "(X)")) };
                let less_ji = less.replace("(Y)", "src[j]").replace("(X)", "src[i]");
                let less_ins = less.replace("(Y)", "x").replace("(X)", "a[j - 1]");
                self.helper(&name, format!("static void {}({} *l)", name, lt), move |_| {
                    format!(
                        "    int64_t n = l->len;\n    if (n < 2) return;\n    {et} *a = l->ptr;\n    enum {{ RUN = 24 }};\n    for (int64_t lo = 0; lo < n; lo += RUN) {{\n        int64_t hi = lo + RUN < n ? lo + RUN : n;\n        for (int64_t i = lo + 1; i < hi; i++) {{\n            {et} x = a[i];\n            int64_t j = i;\n            while (j > lo && {less_ins}) {{ a[j] = a[j - 1]; j--; }}\n            a[j] = x;\n        }}\n    }}\n    if (n <= RUN) return;\n    {et} *tmp = uni_alloc(sizeof *tmp * (size_t)n), *src = a, *dst = tmp;\n    for (int64_t w = RUN; w < n; w *= 2) {{\n        for (int64_t lo = 0; lo < n; lo += 2 * w) {{\n            int64_t mid = lo + w < n ? lo + w : n, hi = lo + 2 * w < n ? lo + 2 * w : n;\n            int64_t i = lo, j = mid, k = lo;\n            while (i < mid && j < hi) {{ if ({less_ji}) dst[k++] = src[j++]; else dst[k++] = src[i++]; }}\n            while (i < mid) dst[k++] = src[i++];\n            while (j < hi) dst[k++] = src[j++];\n        }}\n        {et} *t = src; src = dst; dst = t;\n    }}\n    if (src != a) memcpy(a, src, sizeof *a * (size_t)n);\n    free(tmp);\n",
                        et = et, less_ins = less_ins, less_ji = less_ji
                    )
                })
            }
            _ => unreachable!(),
        }
    }

    fn builtin(&mut self, b: Builtin, args: &[ir::Arg], ty: &Ty, span: Span) -> String {
        if b == Builtin::Std(ir::StdFn::SysContainPanic) {
            return self.contain_panic(args);
        }
        // A function value given to a builtin is called by it; a closure written here is
        // noted where it is generated.
        if args.iter().any(|a| matches!(a.expr.ty, Ty::Fn(..)) && !matches!(a.expr.kind, K::Closure(_))) {
            self.note(|r| r.any = true);
        }
        // What an argument points into is held while later ones are worked out and the
        // builtin runs, as a call's arguments are.
        // (`sort_by` and `retain` hold theirs while their closure runs.)
        if args.len() >= 2 && !matches!(b, Builtin::ListSortBy | Builtin::ListRetain) && !std::mem::replace(&mut self.in_builtin, false) {
            let parts: Vec<(&ir::Expr, ParamMode)> = args.iter().map(|a| (&a.expr, a.mode)).collect();
            let place = matches!(b, Builtin::MapSlot | Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite);
            return self.in_order_modes(&parts, ty, span, place, |g| {
                g.in_builtin = true;
                g.builtin(b, args, ty, span)
            });
        }
        // `text.push("{a},{b}\n")` writes the pieces straight into `text`, with no string in
        // between, unless a piece reads `text` itself, or `text` is inside a `shared mut`
        // object, which a piece may read through another handle while `text` grows.
        if b == Builtin::StringPush && !self.inside_shared(&args[0].expr) {
            let inner = match &args[1].expr.kind {
                K::Coerce(Coerce::StrView, x) => &**x,
                _ => &args[1].expr,
            };
            if let (K::Interp(parts), Some(root)) = (&inner.kind, crate::check::place_root(&args[0].expr)) {
                let mut reads_target = false;
                ir::walk_expr(inner, &mut |e| reads_target |= matches!(e.kind, K::Local(id) if id == root));
                if !reads_target {
                    let target = self.mut_arg(&args[0].expr);
                    let o = self.fresh_name("o");
                    let mut code = format!("uni_out {} = uni_out_string({}); ", o, target);
                    for p in parts {
                        code.push_str(&self.write_part(&format!("&{}", o), p));
                        code.push(' ');
                    }
                    return format!("({{ {}}})", code);
                }
            }
        }
        // Builtins that take several arguments get them evaluated left to right.
        let special = matches!(b, Builtin::Print | Builtin::Eprint | Builtin::ListContains | Builtin::ListFilled);
        if !special && args.len() >= 2 && needs_order(args.iter().map(|a| &a.expr)) {
            let items: Vec<(&ir::Expr, Pass)> = args
                .iter()
                .map(|a| {
                    let p = match a.mode {
                        ParamMode::Mut => Pass::Change,
                        ParamMode::Own => Pass::Value,
                        ParamMode::Read => Pass::Borrow,
                    };
                    (&a.expr, p)
                })
                .collect();
            let (pre, vals) = self.operands(&items);
            let pre_args: Vec<ir::Arg> = vals
                .iter()
                .zip(args)
                .map(|(v, a)| {
                    // A literal stays one: `__objc` reads its operation from it.
                    if matches!(a.expr.kind, K::CStr(_)) {
                        return a.clone();
                    }
                    ir::Arg { expr: ir::Expr { kind: K::Hoisted(v.clone(), a.mode == ParamMode::Mut, a.mode == ParamMode::Own), ty: a.expr.ty.clone(), span: a.expr.span }, mode: a.mode }
                })
                .collect();
            let inner = self.builtin_inner(b, &pre_args, ty, span);
            return wrap(pre, inner);
        }
        self.builtin_inner(b, args, ty, span)
    }

    /// `sys.contain_panic(task, fallback)`: the fallback is a function that writes what the
    /// named function returns where the task's result goes.
    fn contain_panic(&mut self, args: &[ir::Arg]) -> String {
        self.uses_sync = true;
        let t = self.borrow(&args[0].expr);
        let fallback = match args.get(1).map(|a| &a.expr.kind) {
            Some(K::FnRef(fid, _)) => {
                let Ty::Task(rt) = &args[0].expr.ty else { unreachable!() };
                let rct = self.c_type(rt);
                let w = self.fn_wrapper(*fid, &args[1].expr.ty);
                let name = format!("uni_fallback_{}", w);
                self.helper(&name, format!("static void {}(void *slot)", name), move |_| format!("    *({} *)slot = {}(NULL);\n", rct, w))
            }
            _ => "NULL".to_string(),
        };
        format!("uni_contain({}, {})", t, fallback)
    }

    /// `sort`, `reverse` and `swap` on a fixed array use the list's code, through a list
    /// header laid over the array's elements. Returns the list type and, for an array, how
    /// to write that header given the array's address (`{}`).
    fn array_as_list(&mut self, t: &Ty) -> (Ty, Option<String>) {
        match t {
            Ty::Array(elem, n) => {
                let lt = Ty::List(elem.clone());
                let ct = self.c_type(&lt);
                (lt, Some(format!("&({}){{ .ptr = ({{}})->a, .len = {}, .cap = {} }}", ct, n, n)))
            }
            _ => (t.clone(), None),
        }
    }

    fn builtin_inner(&mut self, b: Builtin, args: &[ir::Arg], ty: &Ty, span: Span) -> String {
        let arg = |g: &mut Self, i: usize| -> String {
            let a = &args[i];
            if let K::Hoisted(v, _, _) = &a.expr.kind {
                return v.clone();
            }
            match a.mode {
                ParamMode::Mut => g.mut_arg(&a.expr),
                ParamMode::Own => g.expr(&a.expr),
                ParamMode::Read => g.borrow(&a.expr),
            }
        };
        match b {
            Builtin::Objc => {
                let K::CStr(op) = &args[0].expr.kind else { unreachable!() };
                let op = op.clone();
                let vals: Vec<String> = (1..args.len()).map(|i| arg(self, i)).collect();
                let types: Vec<Ty> = args[1..].iter().map(|a| a.expr.ty.clone()).collect();
                let f = self.objc_helper(&op, &types, ty);
                format!("{}({})", f, vals.join(", "))
            }
            Builtin::Print | Builtin::Eprint => {
                let file = if b == Builtin::Print { "&uni_stdout_v" } else { "&uni_stderr_v" };
                // A line is written whole, though other threads print too. When working out
                // its values runs nothing but the runtime's own code, the stream is locked
                // around the line (`flockfile`); when it may call something, which may wait
                // for a thread that prints, or leave with `?`, the line is made in a buffer
                // the thread keeps (a statement temporary, dropped if the statement is left)
                // and written with one call.
                let parts: Vec<&ir::Expr> = match args.first().map(|a| &a.expr.kind) {
                    Some(K::Interp(ps)) => ps.iter().filter_map(|p| if let ir::IPart::Expr(e, _) = p { Some(e) } else { None }).collect(),
                    _ => args.first().map(|a| &a.expr).into_iter().collect(),
                };
                let mut seen = vec![];
                let lock = parts.iter().all(|e| is_simple(e) && self.fmt_pure(&e.ty, &mut seen));
                let buf = if lock { String::new() } else { self.add_temp(&Ty::String, true) };
                let out = self.fresh_name("pl");
                let line = format!("&{}", out);
                let o = if lock { file } else { line.as_str() };
                let mut code = String::new();
                if let Some(a) = args.first() {
                    if let K::Interp(parts) = &a.expr.kind {
                        for p in parts {
                            code.push_str(&self.write_part(o, p));
                            code.push(' ');
                        }
                    } else {
                        let v = self.borrow(&a.expr);
                        code.push_str(&self.fmt_stmt(&a.expr.ty, o, &v, "false"));
                        code.push(' ');
                    }
                }
                code.push_str(&format!("uni_write_byte({}, '\\n');", o));
                if lock {
                    format!("({{ uni_out_lock({f}); {} uni_out_unlock({f}); }})", code, f = file)
                } else {
                    format!("({{ {b} = uni_line_take(); uni_out {} = uni_out_string(&{b}); {} uni_line_put({}, &{b}); }})", out, code, file, b = buf)
                }
            }
            Builtin::Panic => {
                let v = arg(self, 0);
                format!("({{ uni_str _pm = {}; uni_trap({}, \"%.*s\", (int)_pm.len, (const char *)_pm.ptr); }})", v, self.loc(span))
            }
            Builtin::IsOk => format!("(!{}.is_err)", arg(self, 0)),
            Builtin::IsError => format!("({}.is_err)", arg(self, 0)),
            Builtin::IsSome | Builtin::IsNone => {
                let v = arg(self, 0);
                let t = &args[0].expr.ty;
                let has = if t.is_nullable_ptr_option() { format!("({} != NULL)", v) } else { format!("{}.has", v) };
                if b == Builtin::IsSome {
                    format!("({})", has)
                } else {
                    format!("(!{})", has)
                }
            }
            Builtin::Copy => {
                let t = args[0].expr.ty.clone();
                let v = arg(self, 0);
                // `handle.copy()` itself makes a new object with a copy of the value.
                if let Ty::Shared(e, _) = &t {
                    let e = (**e).clone();
                    let name = format!("uni_deepcopy_{}", self.mangle(&t));
                    let ct = self.c_type(&t);
                    let c = self.copy_expr(&e, "x->value");
                    let new = self.rc_helper("new", &e);
                    return format!("{}({})", self.helper(&name, format!("static {} {}({} x)", ct, name, ct), move |_| format!("    if (!x) return x;\n    return {}({});\n", new, c)), v);
                }
                self.copy_to(&t, ty, &v)
            }
            Builtin::Parse => {
                let Ty::Result(inner, _) = ty else { unreachable!() };
                let inner = (**inner).clone();
                let rt = self.c_type(ty);
                let it = self.c_type(&inner);
                let name = format!("uni_parse_{}", self.mangle(&inner));
                self.helper(&name, format!("static {} {}(uni_str s)", rt, name), move |_| match &inner {
                    Ty::Int(k) => {
                        let ok = if k.signed() { format!("({})(int64_t)bits", it) } else { format!("({})bits", it) };
                        format!(
                            "    {} r = {{0}};\n    uint64_t bits;\n    if (uni_parse_int(s, {}, INT64_C({}), UINT64_C({}), &bits)) r.ok = {};\n    else {{ r.is_err = true; r.err = uni_error_parse(\"invalid integer: \", s); }}\n    return r;\n",
                            rt,
                            k.signed(),
                            if k.signed() { k.min() } else { 0 },
                            k.max(),
                            ok
                        )
                    }
                    _ => format!(
                        "    {} r = {{0}};\n    double d;\n    if (uni_parse_float(s, {}, &d)) r.ok = ({})d;\n    else {{ r.is_err = true; r.err = uni_error_parse(\"invalid number: \", s); }}\n    return r;\n",
                        rt,
                        inner == Ty::F32,
                        it
                    ),
                });
                let v = arg(self, 0);
                format!("{}({})", name, v)
            }
            Builtin::MathSqrt
            | Builtin::MathAbs
            | Builtin::MathFloor
            | Builtin::MathCeil
            | Builtin::MathRound
            | Builtin::MathSin
            | Builtin::MathCos
            | Builtin::MathTan
            | Builtin::MathAtan2
            | Builtin::MathExp
            | Builtin::MathLn
            | Builtin::MathPow
            | Builtin::MathMin
            | Builtin::MathMax
            | Builtin::MathClamp => {
                let base = match b {
                    Builtin::MathSqrt => "sqrt",
                    Builtin::MathAbs => "fabs",
                    Builtin::MathFloor => "floor",
                    Builtin::MathCeil => "ceil",
                    Builtin::MathRound => "round",
                    Builtin::MathSin => "uni_m_sin",
                    Builtin::MathCos => "uni_m_cos",
                    Builtin::MathTan => "uni_m_tan",
                    Builtin::MathAtan2 => "uni_m_atan2",
                    Builtin::MathExp => "uni_m_exp",
                    Builtin::MathLn => "uni_m_log",
                    Builtin::MathPow => "uni_m_pow",
                    Builtin::MathMin => "uni_min",
                    Builtin::MathMax => "uni_max",
                    _ => "uni_clamp",
                };
                let vals: Vec<String> = (0..args.len()).map(|i| arg(self, i)).collect();
                // The C library's own differ in their last bits from system to system
                // (runtime_math.h). One rounding more gives the same `f32` everywhere too.
                let own = base.starts_with("uni_m_");
                self.uses_math |= own;
                match ty {
                    Ty::F32 if own => format!("((float){}({}))", base, vals.join(", ")),
                    // Of integers only `min`, `max` and `clamp`, in 64 bits.
                    Ty::Int(k) => format!("(({}){}{}({}))", self.c_type(ty), base, if k.signed() { "i" } else { "u" }, vals.join(", ")),
                    Ty::F32 => format!("{}f({})", base, vals.join(", ")),
                    _ => format!("{}({})", base, vals.join(", ")),
                }
            }
            Builtin::OsArgs => "uni_args".into(),
            Builtin::WeakGet => {
                let Ty::Weak(inner, _) = &args[0].expr.ty else { unreachable!() };
                let f = self.rc_helper("get", &inner.clone());
                format!("{}({})", f, arg(self, 0))
            }
            Builtin::RefCount => {
                let atomic = matches!(&args[0].expr.ty, Ty::Shared(t, _) if self.atomic_types.contains(&**t));
                let v = arg(self, 0);
                if atomic {
                    format!("((int64_t)__atomic_load_n(&({})->strong, __ATOMIC_RELAXED))", v)
                } else {
                    format!("((int64_t)({})->strong)", v)
                }
            }
            Builtin::Spawn => {
                let Ty::Task(rt) = ty else { unreachable!() };
                let rt = (**rt).clone();
                let f = self.spawn_helper(&args[0].expr.ty.clone(), &rt);
                format!("{}({})", f, arg(self, 0))
            }
            Builtin::Std(f) => {
                self.uses_std = true;
                let a: Vec<String> = (0..args.len()).map(|i| arg(self, i)).collect();
                self.std_call(f, &a, ty)
            }
            Builtin::ListFirst | Builtin::ListLast => {
                let lt = self.c_type(&args[0].expr.ty);
                let ot = self.c_type(ty);
                let l = arg(self, 0);
                let n = self.fresh_name("l");
                let at = if b == Builtin::ListFirst { "0".to_string() } else { format!("{}.len - 1", n) };
                if ty.is_nullable_ptr_option() {
                    format!("({{ {} {} = {}; {}.len ? {}.ptr[{}] : NULL; }})", lt, n, l, n, n, at)
                } else {
                    format!("({{ {} {} = {}; {} _o = {{0}}; if ({}.len) {{ _o.has = true; _o.value = {}.ptr[{}]; }} _o; }})", lt, n, l, ot, n, n, at)
                }
            }
            Builtin::ToC => format!("uni_str_to_c({})", arg(self, 0)),
            Builtin::CStringPtr => format!("((uint8_t *)({}).ptr)", arg(self, 0)),
            Builtin::Alloc => {
                let Ty::Ptr(t) = ty else { unreachable!() };
                let et = self.c_type(t);
                format!("(({} *)uni_alloc_array({}, sizeof({}), {}))", et, arg(self, 0), et, self.loc(span))
            }
            Builtin::Free => format!("free((void *)({}))", arg(self, 0)),
            Builtin::SizeOf => {
                let Ty::Ptr(t) = &args[0].expr.ty else { unreachable!() };
                let et = self.c_type(t);
                format!("((int64_t)sizeof({}))", et)
            }
            Builtin::ArenaNew => format!("uni_arena_new({})", arg(self, 0)),
            Builtin::ArenaAlloc => {
                let Ty::Ptr(t) = ty else { unreachable!() };
                let et = self.c_type(t);
                format!("(({} *)uni_arena_alloc({}, {}, sizeof({}), _Alignof({}), {}))", et, arg(self, 0), arg(self, 1), et, et, self.loc(span))
            }
            Builtin::ArenaRelease => format!("uni_arena_release({})", arg(self, 0)),
            Builtin::MapNew => {
                let ct = self.c_type(ty);
                format!("(({}){{0}})", ct)
            }
            Builtin::MapLit => {
                let ct = self.c_type(ty);
                let m = self.fresh_name("m");
                let mut code = format!("{} {} = {{0}}; ", ct, m);
                let is_map = matches!(ty, Ty::Map(..));
                let step = if is_map { 2 } else { 1 };
                let op = if is_map { "put" } else { "insert" };
                let f = self.map_helper(ty, op);
                for pair in args.chunks(step) {
                    let mut vals = vec![];
                    for a in pair {
                        let at = self.c_type(&a.expr.ty);
                        let v = if a.mode == ParamMode::Read { self.borrow(&a.expr) } else { self.expr(&a.expr) };
                        let n = self.fresh_name("e");
                        code.push_str(&format!("{} {} = {}; ", at, n, v));
                        vals.push(n);
                    }
                    let call = format!("{}(&{}, {});", f, m, vals.join(", "));
                    code.push_str(if is_map { &call } else { &call });
                    code.push(' ');
                }
                format!("({{ {}{}; }})", code, m)
            }
            Builtin::MapGet | Builtin::MapRemove | Builtin::MapContains | Builtin::SetRemove => {
                let mt = args[0].expr.ty.clone();
                let op = match b {
                    Builtin::MapGet => "get",
                    Builtin::MapRemove => "remove",
                    Builtin::MapContains => "contains",
                    _ => "remove_item",
                };
                let f = self.map_helper(&mt, op);
                let m = if b == Builtin::MapGet || b == Builtin::MapContains { format!("&{}", self.lvalue(&args[0].expr)) } else { arg(self, 0) };
                let k = arg(self, 1);
                format!("{}({}, {})", f, m, k)
            }
            Builtin::MapSlot => {
                let f = self.map_helper(&args[0].expr.ty.clone(), "slot");
                format!("(*{}({}, {}, {}))", f, arg(self, 0), arg(self, 1), arg(self, 2))
            }
            Builtin::MapClear => {
                let f = self.map_helper(&args[0].expr.ty.clone(), "clear");
                format!("{}({})", f, arg(self, 0))
            }
            Builtin::SetInsert => {
                let f = self.map_helper(&args[0].expr.ty.clone(), "insert");
                format!("{}({}, {})", f, arg(self, 0), arg(self, 1))
            }
            Builtin::MutexNew => {
                let Ty::Mutex(inner) = ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let d = self.result_drop(&inner);
                format!("({{ {} _v = {}; uni_mutex *_m = uni_mutex_new(sizeof _v, {}); memcpy(_m->value, &_v, sizeof _v); _m; }})", it, arg(self, 0), d)
            }
            Builtin::MutexLock => {
                let it = self.c_type(ty);
                format!("(*({} *)uni_mutex_lock({}, {}))", it, arg(self, 0), self.loc(span))
            }
            Builtin::ChanNew => {
                let Ty::Channel(inner) = ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let d = self.result_drop(&inner);
                format!("uni_chan_new(sizeof({}), {})", it, d)
            }
            Builtin::ChanSend => {
                let it = self.c_type(&args[1].expr.ty.clone());
                format!("({{ {} _v = {}; uni_chan_send({}, &_v, {}); }})", it, arg(self, 1), arg(self, 0), self.loc(span))
            }
            Builtin::ChanReceive | Builtin::ChanReceiveTimeout => {
                let Ty::Channel(inner) = &args[0].expr.ty else { unreachable!() };
                let inner = (**inner).clone();
                let recv = self.chan_recv_helpers(&inner, b == Builtin::ChanReceiveTimeout);
                if b == Builtin::ChanReceive {
                    format!("{}({})", recv, arg(self, 0))
                } else {
                    format!("{}({}, {})", recv, arg(self, 0), arg(self, 1))
                }
            }
            Builtin::ChanReceiveTimeoutBlocking => {
                let Ty::Channel(inner) = &args[0].expr.ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let rt = self.c_type(ty);
                let (some, none) = self.opt_from_ptr(&inner);
                format!(
                    "({{ {} _v; void *e = &_v; int64_t _ms = {}; int _g = uni_chan_recv_timeout_blocking({}, &_v, _ms); {} _r; if (_g < 0) {{ _r.is_err = true; _r.err = uni_chan_timeout_error(_ms < 0 ? 0 : _ms); }} else {{ _r.is_err = false; _r.ok = _g ? {} : {}; }} _r; }})",
                    it,
                    arg(self, 1),
                    arg(self, 0),
                    rt,
                    some,
                    none
                )
            }
            Builtin::ChanIsClosed => format!("uni_chan_is_closed({})", arg(self, 0)),
            Builtin::SelectFirst => unreachable!("`select` waits in `await_stmt`"),
            Builtin::SelectBlocking => {
                let pairs = args.len() / 2;
                let mut code = String::from("({ ");
                let mut chans = vec![];
                let mut arms = vec![];
                let mut take = vec![];
                for i in 0..pairs {
                    let Ty::Channel(inner) = &args[2 * i].expr.ty else { unreachable!() };
                    let inner = (**inner).clone();
                    let (st, deliver) = self.chan_recv_struct(&inner);
                    let a = self.fresh_name("arm");
                    code.push_str(&format!("struct {} {} = {{0}}; {}.r.deliver = {}; ", st, a, a, deliver));
                    chans.push(arg(self, 2 * i));
                    let place = arg(self, 2 * i + 1);
                    arms.push(format!("&{}.r", a));
                    take.push(format!("if (_w == {}) *{} = {}.result;", i, place, a));
                }
                // A time limit below zero is none at all: it has passed already.
                let ms = if args.len() % 2 == 1 { format!("({{ int64_t _ms = {}; _ms < 0 ? 0 : _ms; }})", arg(self, args.len() - 1)) } else { "-1".to_string() };
                let size = pairs.max(1);
                code.push_str(&format!(
                    "uni_chan *_c[{}] = {{{}}}; uni_recv *_r[{}] = {{{}}}; int _w = uni_select_blocking(_c, _r, {}, {}); {} (int64_t)_w; }})",
                    size,
                    chans.join(", "),
                    size,
                    arms.join(", "),
                    pairs,
                    ms,
                    take.join(" ")
                ));
                code
            }
            Builtin::RwLockNew => {
                let Ty::RwLock(inner) = ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let d = self.result_drop(&inner);
                format!("({{ {} _v = {}; uni_rwlock *_l = uni_rwlock_new(sizeof _v, {}); memcpy(_l->value, &_v, sizeof _v); _l; }})", it, arg(self, 0), d)
            }
            Builtin::RwLockRead | Builtin::RwLockWrite => {
                let it = self.c_type(ty);
                let f = if b == Builtin::RwLockRead { "uni_rwlock_read" } else { "uni_rwlock_write" };
                format!("(*({} *){}({}, {}))", it, f, arg(self, 0), self.loc(span))
            }
            Builtin::AtomicNew => {
                let it = self.c_type(&args[0].expr.ty.clone());
                format!("({{ {} _v = {}; uni_atomic *_a = uni_atomic_alloc(); atomic_init(UNI_ATOMIC({}, _a), _v); _a; }})", it, arg(self, 0), it)
            }
            Builtin::AtomicLoad
            | Builtin::AtomicStore
            | Builtin::AtomicSwap
            | Builtin::AtomicCompareExchange
            | Builtin::AtomicFetchAdd
            | Builtin::AtomicFetchSub
            | Builtin::AtomicFetchMax
            | Builtin::AtomicFetchMin => {
                let Ty::Atomic(inner) = &args[0].expr.ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let p = format!("UNI_ATOMIC({}, {})", it, arg(self, 0));
                match b {
                    Builtin::AtomicLoad => format!("atomic_load({})", p),
                    Builtin::AtomicStore => format!("atomic_store({}, {})", p, arg(self, 1)),
                    Builtin::AtomicSwap => format!("atomic_exchange({}, {})", p, arg(self, 1)),
                    Builtin::AtomicCompareExchange => {
                        let (e, n) = (arg(self, 1), arg(self, 2));
                        format!("({{ {} _e = {}; atomic_compare_exchange_strong({}, &_e, {}); }})", it, e, p, n)
                    }
                    Builtin::AtomicFetchAdd | Builtin::AtomicFetchSub if !self.debug() => {
                        let f = if b == Builtin::AtomicFetchAdd { "atomic_fetch_add" } else { "atomic_fetch_sub" };
                        format!("{}({}, {})", f, p, arg(self, 1))
                    }
                    _ => {
                        let op = match b {
                            Builtin::AtomicFetchAdd => "add",
                            Builtin::AtomicFetchSub => "sub",
                            Builtin::AtomicFetchMax => "max",
                            _ => "min",
                        };
                        let Ty::Int(k) = &inner else { unreachable!() };
                        let name = format!("uni_atomic_{}_{}", op, k.name());
                        let kname = k.name();
                        let it2 = it.clone();
                        let proto = format!("static {} {}(_Atomic({}) *p, {} v, int line, int col)", it, name, it, it);
                        let f = self.helper(&name, proto, move |_| match op {
                            "add" | "sub" => format!(
                                "    {} old = atomic_load(p), r;\n    do {{\n        if (__builtin_{}_overflow(old, v, &r)) uni_trap(line, col, \"integer overflow: %lld {} %lld does not fit in `{}`\", (long long)old, (long long)v);\n    }} while (!atomic_compare_exchange_weak(p, &old, r));\n    return old;\n",
                                it2,
                                op,
                                if op == "add" { "+" } else { "-" },
                                kname
                            ),
                            _ => format!(
                                "    (void)line;\n    (void)col;\n    {} old = atomic_load(p);\n    while (old {} v && !atomic_compare_exchange_weak(p, &old, v)) {{}}\n    return old;\n",
                                it2,
                                if op == "max" { "<" } else { ">" }
                            ),
                        });
                        format!("{}({}, {}, {})", f, p, arg(self, 1), self.loc(span))
                    }
                }
            }
            Builtin::ChanReceiveBlocking | Builtin::ChanTryReceive => {
                let Ty::Channel(inner) = &args[0].expr.ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let ot = self.c_type(ty);
                let f = if b == Builtin::ChanTryReceive { "uni_chan_try_recv" } else { "uni_chan_recv_blocking" };
                let some = if ty.is_nullable_ptr_option() { "_v".to_string() } else { format!("(({}){{ .has = true, .value = _v }})", ot) };
                let none = if ty.is_nullable_ptr_option() { "NULL".to_string() } else { format!("(({}){{0}})", ot) };
                format!("({{ {} _v; {}({}, &_v) ? {} : {}; }})", it, f, arg(self, 0), some, none)
            }
            Builtin::ChanClose => format!("uni_chan_close({})", arg(self, 0)),
            Builtin::Sleep => format!("uni_sleep({})", arg(self, 0)),
            Builtin::SleepBlocking => format!("uni_sleep_blocking({})", arg(self, 0)),
            Builtin::NowMs => "uni_now_ms()".into(),
            Builtin::NowUs => "uni_clock_us()".into(),
            // `dev.keep(value)`: after a restart by `uni dev`, the state the last version
            // handed over is put into the value. Otherwise it is the value.
            Builtin::BenchKeep => {
                let t = args[0].expr.ty.clone();
                let ct = self.c_type(&t);
                let k = self.fresh_name("kept");
                format!("({{ {} {} = {}; __asm__ volatile(\"\" : : \"r\"(&{}) : \"memory\"); {}; }})", ct, k, arg(self, 0), k, k)
            }
            Builtin::DevKeep => {
                let v = arg(self, 0);
                if !self.opts.dev {
                    return v;
                }
                self.dev_keeps = true;
                let t = args[0].expr.ty.clone();
                let (ct, layout) = (self.c_type(&t), self.layout_of(&t, &mut vec![]));
                let k = self.fresh_name("keep");
                format!("({{ {} {} = {}; uni_dev_keep(&{}, sizeof {}, {}, UINT64_C({})); {}; }})", ct, k, v, k, k, c_string(ct.as_bytes()), fnv(&layout), k)
            }
            // `dev.checkpoint()`: a point where new code may be taken; with the state, a
            // point where `main` may be started again in new code.
            Builtin::DevCheckpoint => {
                if !self.opts.dev {
                    return "((void)0)".into();
                }
                match args.first() {
                    Some(a) => {
                        let t = a.expr.ty.clone();
                        let (ct, layout) = (self.c_type(&t), self.layout_of(&t, &mut vec![]));
                        let v = arg(self, 0);
                        format!("uni_dev_poll({}, sizeof({}), {}, UINT64_C({}))", v, ct, c_string(ct.as_bytes()), fnv(&layout))
                    }
                    None => "uni_dev_poll(NULL, 0, NULL, 0)".into(),
                }
            }
            Builtin::TaskCancel => format!("({{ uni_task *_c = {}; uni_task_drop(&_c); }})", arg(self, 0)),
            Builtin::TaskIsDone => format!("uni_task_is_done({})", arg(self, 0)),
            Builtin::TaskDetach => format!("uni_task_detach({})", arg(self, 0)),
            Builtin::TaskWait => {
                let t = arg(self, 0);
                let loc = self.loc(span);
                if *ty == Ty::Void {
                    format!("({{ uni_task *_t = {}; uni_task_wait(_t, {}); uni_task_wait_done(_t); }})", t, loc)
                } else {
                    let rt = self.c_type(ty);
                    format!("({{ uni_task *_t = {}; uni_task_wait(_t, {}); {} _r = *({} *)_t->result; uni_task_wait_done(_t); _r; }})", t, loc, rt, rt)
                }
            }
            // Of two props of a component (`__same_props`): one function, which holds nothing.
            Builtin::Same if matches!(args[0].expr.ty, Ty::Fn(..)) => {
                let (a, b) = (arg(self, 0), arg(self, 1));
                let (x, y) = (self.fresh_name("p"), self.fresh_name("p"));
                format!("({{ __typeof__({a}) {x} = {a}; __typeof__({b}) {y} = {b}; !{x}.env && !{y}.env && {x}.call == {y}.call; }})")
            }
            Builtin::Same => format!("({} == {})", arg(self, 0), arg(self, 1)),
            Builtin::BoxNew => {
                let Ty::Boxed(inner) = ty else { unreachable!() };
                let inner = (**inner).clone();
                let it = self.c_type(&inner);
                let name = format!("uni_box_{}", self.mangle(&inner));
                self.helper(&name, format!("static inline {} *{}({} v)", it, name, it), |_| "    __typeof__(v) *p = uni_alloc(sizeof *p);\n    *p = v;\n    return p;\n".into());
                let v = arg(self, 0);
                format!("{}({})", name, v)
            }
            Builtin::ListNew => {
                let ct = self.c_type(ty);
                format!("(({}){{0}})", ct)
            }
            Builtin::ListWithCapacity => {
                let f = self.list_helper(ty, "with_capacity");
                let n = arg(self, 0);
                format!("{}({})", f, n)
            }
            Builtin::ListFilled => {
                let zero = match &args[0].expr.kind {
                    K::Int(0) | K::Bool(false) | K::Char(0) | K::NoneLit => true,
                    K::Float(s) => !s.starts_with('-') && s.parse::<f64>().map(|v| v == 0.0).unwrap_or(false),
                    _ => false,
                };
                if zero {
                    let f = self.list_helper(ty, "zeroed");
                    let n = arg(self, 1);
                    format!("{}({})", f, n)
                } else {
                    let f = self.list_helper(ty, "filled");
                    let v = arg(self, 0);
                    let n = arg(self, 1);
                    format!("{}({}, {})", f, v, n)
                }
            }
            Builtin::ListPush | Builtin::ListPop | Builtin::ListClear | Builtin::ListTruncate | Builtin::ListReverse | Builtin::ListSort | Builtin::ListSortBy | Builtin::ListRetain => {
                let lt = args[0].expr.ty.clone();
                let op = match b {
                    Builtin::ListPush => "push",
                    Builtin::ListPop => "pop",
                    Builtin::ListClear => "clear",
                    Builtin::ListTruncate => "truncate",
                    Builtin::ListReverse => "reverse",
                    Builtin::ListSortBy => "sort_by",
                    Builtin::ListRetain => "retain",
                    _ => "sort",
                };
                let (lt, over) = self.array_as_list(&lt);
                let f = self.list_helper(&lt, op);
                // A closure runs during these: the list is held meanwhile.
                let given: Vec<(&ir::Expr, ParamMode)> = if matches!(b, Builtin::ListSortBy | Builtin::ListRetain) { args.iter().map(|a| (&a.expr, a.mode)).collect() } else { vec![] };
                let (before, after, region) = self.call_guards(&given, span);
                let mut vals: Vec<String> = (0..args.len()).map(|i| arg(self, i)).collect();
                if let Some(r) = region {
                    self.close_region(r);
                }
                if let Some(over) = over {
                    vals[0] = over.replace("{}", &vals[0]);
                }
                if !before.is_empty() {
                    return format!("({{ {}{}({}); {}}})", before, f, vals.join(", "), after);
                }
                format!("{}({})", f, vals.join(", "))
            }
            Builtin::ListSwap | Builtin::ListInsert | Builtin::ListRemove => {
                let lt = args[0].expr.ty.clone();
                let (lt, over) = self.array_as_list(&lt);
                let op = match b {
                    Builtin::ListSwap => "swap",
                    Builtin::ListInsert => "insert",
                    _ => "remove",
                };
                let f = self.list_helper(&lt, op);
                let mut vals: Vec<String> = (0..args.len()).map(|i| arg(self, i)).collect();
                if let Some(over) = over {
                    vals[0] = over.replace("{}", &vals[0]);
                }
                vals.push(self.loc(span));
                format!("{}({})", f, vals.join(", "))
            }
            Builtin::ListContains | Builtin::ListIndexOf => {
                let rt = args[0].expr.ty.clone();
                let elem = match &rt {
                    Ty::List(e) | Ty::Slice(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let et = self.c_type(&elem);
                let name = format!("uni_index_of_{}", self.mangle(&elem));
                // Text is looked up by a view of it, as in a map.
                let text = elem == Ty::String;
                let vt = if text { "uni_str".to_string() } else { et.clone() };
                let eq = if text { "uni_str_eq(uni_as_str(p[i]), v)".to_string() } else { self.eq_expr(&elem, "p[i]", "v") };
                self.helper(&name, format!("static int64_t {}({} *p, int64_t n, {} v)", name, et, vt), move |_| {
                    format!("    for (int64_t i = 0; i < n; i++) if ({}) return i;\n    return -1;\n", eq)
                });
                let rct = self.c_type(&rt);
                let lv = self.lvalue(&args[0].expr);
                let v = self.borrow(&args[1].expr);
                // In generic code the value is given as it is kept.
                let v = if text && args[1].expr.ty == Ty::String { format!("uni_as_str({})", v) } else { v };
                let c = self.fresh_name("c");
                let at = format!("{} *{} = &{}; int64_t {}_at = {}({}->ptr, {}->len, {})", rct, c, lv, c, name, c, c, v);
                if b == Builtin::ListContains {
                    format!("({{ {}; {}_at >= 0; }})", at, c)
                } else {
                    let ot = self.c_type(ty);
                    format!("({{ {}; ({}){{ .has = {}_at >= 0, .value = {}_at }}; }})", at, ot, c, c)
                }
            }
            Builtin::StringNew => "((uni_String){0})".into(),
            Builtin::StringPush => format!("uni_string_push({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StringPushChar => format!("uni_string_push_char({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StringClear => format!("uni_string_clear({})", arg(self, 0)),
            Builtin::StrIsEmpty => format!("({}.len == 0)", arg(self, 0)),
            Builtin::StrStartsWith => format!("uni_str_starts_with({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrEndsWith => format!("uni_str_ends_with({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrContains => format!("uni_str_contains({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrContainsChar => format!("uni_str_contains_char({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrFind | Builtin::StrRfind => {
                let ot = self.c_type(ty);
                let a = arg(self, 0);
                let b2 = arg(self, 1);
                let f = self.fresh_name("f");
                let find = if b == Builtin::StrFind { "uni_str_find" } else { "uni_str_rfind" };
                format!("({{ int64_t {} = {}({}, {}); ({}){{ .has = {} >= 0, .value = {} }}; }})", f, find, a, b2, ot, f, f)
            }
            Builtin::StrStripPrefix | Builtin::StrStripSuffix => {
                let ot = self.c_type(ty);
                let (s, part) = (self.fresh_name("s"), self.fresh_name("part"));
                let (has, at) = if b == Builtin::StrStripPrefix { ("starts", format!("{}.len", part)) } else { ("ends", "0".to_string()) };
                format!(
                    "({{ uni_str {s} = {}, {part} = {}; uni_str_{has}_with({s}, {part}) ? ({ot}){{ .has = true, .value = {{ UNI_PADD({s}.ptr, {at}), {s}.len - {part}.len }} }} : ({ot}){{0}}; }})",
                    arg(self, 0),
                    arg(self, 1)
                )
            }
            Builtin::StrSplitOnce => {
                let Ty::Option(pair) = ty else { unreachable!() };
                let (ot, pt) = (self.c_type(ty), self.c_type(pair));
                let (s, sep, at) = (self.fresh_name("s"), self.fresh_name("sep"), self.fresh_name("at"));
                format!(
                    "({{ uni_str {s} = {}, {sep} = {}; int64_t {at} = uni_str_find({s}, {sep}); {at} >= 0 ? ({ot}){{ .has = true, .value = ({pt}){{ {{ {s}.ptr, {at} }}, {{ UNI_PADD({s}.ptr, {at} + {sep}.len), {s}.len - {at} - {sep}.len }} }} }} : ({ot}){{0}}; }})",
                    arg(self, 0),
                    arg(self, 1)
                )
            }
            Builtin::StrTakeChars => format!("uni_str_take_chars({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrShorten => format!("uni_str_shorten({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrIsCharBoundary => format!("uni_str_is_char_boundary({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrFloorCharBoundary => format!("uni_str_floor_char_boundary({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrCeilCharBoundary => format!("uni_str_ceil_char_boundary({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrTrim => format!("uni_str_trim({})", arg(self, 0)),
            Builtin::StrToUpper => format!("uni_str_to_upper({})", arg(self, 0)),
            Builtin::StrReplace => format!("uni_str_replace({}, {}, {})", arg(self, 0), arg(self, 1), arg(self, 2)),
            Builtin::StrRepeat => format!("uni_str_repeat({}, {})", arg(self, 0), arg(self, 1)),
            Builtin::StrJoin => {
                let Ty::Slice(e) = &args[0].expr.ty else { unreachable!() };
                let item = if **e == Ty::String { "uni_as_str(_s.ptr[_i])" } else { "_s.ptr[_i]" };
                format!(
                    "({{ __typeof__({}) _s = {}; uni_str _sep = {}; uni_String _r = {{0}}; for (int64_t _i = 0; _i < _s.len; _i++) {{ if (_i) uni_string_push(&_r, _sep); uni_string_push(&_r, {}); }} _r; }})",
                    arg(self, 0), arg(self, 0), arg(self, 1), item
                )
            }
            Builtin::ListExtend => {
                let lt = args[0].expr.ty.clone();
                let Ty::List(e) = &lt else { unreachable!() };
                let e = (**e).clone();
                let push = self.list_helper(&lt, "push");
                let c = self.copy_expr(&e, "_o.ptr[_i]");
                let l = arg(self, 0);
                let o = arg(self, 1);
                if c == "_o.ptr[_i]" {
                    // Elements copied bit for bit: room is made once and they go across in one
                    // `memcpy`, many times faster than a push each for bytes. A slice of the list
                    // itself is found again after the list moves.
                    return format!(
                        "({{ __typeof__({}) _lp = {}; __typeof__({}) _o = {}; if (_o.len > 0) {{ if (_lp->cap - _lp->len < _o.len) {{ bool _in = _lp->ptr && _o.ptr >= _lp->ptr && _o.ptr < _lp->ptr + _lp->len; ptrdiff_t _at = _in ? _o.ptr - _lp->ptr : 0; uni_grow((void **)&_lp->ptr, &_lp->cap, _lp->len + _o.len, sizeof *_lp->ptr); if (_in) _o.ptr = _lp->ptr + _at; }} memmove(_lp->ptr + _lp->len, _o.ptr, sizeof *_lp->ptr * (size_t)_o.len); _lp->len += _o.len; }} }})",
                        l, l, o, o
                    );
                }
                // The list is found once, then each element is pushed.
                format!("({{ __typeof__({}) _lp = {}; __typeof__({}) _o = {}; for (int64_t _i = 0; _i < _o.len; _i++) {}(_lp, {}); }})", l, l, o, o, push, c)
            }
            Builtin::StrToLower => format!("uni_str_to_lower({})", arg(self, 0)),
        }
    }
}

/// The types a value of `t` is directly made of: an element, a payload, a tuple's parts.
fn type_children(t: &Ty) -> Vec<&Ty> {
    match t {
        Ty::Slice(e)
        | Ty::Array(e, _)
        | Ty::List(e)
        | Ty::Boxed(e)
        | Ty::Option(e)
        | Ty::Range(e)
        | Ty::Iter(e)
        | Ty::Shared(e, _)
        | Ty::Weak(e, _)
        | Ty::Task(e)
        | Ty::Mutex(e)
        | Ty::Channel(e)
        | Ty::RwLock(e)
        | Ty::Atomic(e)
        | Ty::Set(e)
        | Ty::Ptr(e) => vec![e],
        Ty::Result(a, b) | Ty::Map(a, b) => vec![a, b],
        Ty::Tuple(ts) => ts.iter().collect(),
        Ty::Fn(ps, r, _) | Ty::CFn(ps, r) => ps.iter().chain(std::iter::once(&**r)).collect(),
        _ => vec![],
    }
}

/// Adds the types of the objects `t` names as `shared mut` or `weak mut`, written anywhere in it.
fn shared_mut_objects(t: &Ty, out: &mut Vec<Ty>) {
    if let Ty::Shared(e, true) | Ty::Weak(e, true) = t {
        out.push((**e).clone());
    }
    for c in type_children(t) {
        shared_mut_objects(c, out);
    }
}
