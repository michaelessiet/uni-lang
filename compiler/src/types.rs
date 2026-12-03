//! Types of the checked program.

use crate::ast::ParamMode;

/// The modes of a `fn` type's parameters, two bits each: `fn(mut S, own T)`. Read-only, the
/// mode of most parameters, is zero, so a type whose parameters are all read-only has no bits
/// set, whatever their number, and two `fn` types are equal only when their modes are.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Modes(u64);

impl Modes {
    pub const READ: Modes = Modes(0);
    /// The most parameters a `fn` type with modes may have.
    pub const MAX: usize = 32;

    pub fn of(modes: impl IntoIterator<Item = ParamMode>) -> Modes {
        let mut m = Modes::READ;
        for (i, mode) in modes.into_iter().enumerate() {
            m = m.with(i, mode);
        }
        m
    }
    pub fn get(self, i: usize) -> ParamMode {
        if i >= Modes::MAX {
            return ParamMode::Read;
        }
        match (self.0 >> (2 * i)) & 3 {
            1 => ParamMode::Mut,
            2 => ParamMode::Own,
            _ => ParamMode::Read,
        }
    }
    pub fn with(self, i: usize, mode: ParamMode) -> Modes {
        if i >= Modes::MAX {
            return self;
        }
        let bits = match mode {
            ParamMode::Read => 0,
            ParamMode::Mut => 1,
            ParamMode::Own => 2,
        };
        Modes((self.0 & !(3 << (2 * i))) | (bits << (2 * i)))
    }
    pub fn all_read(self) -> bool {
        self.0 == 0
    }
    /// The modes left when the parameters `keep` says no to are removed: `fn(void)` is `fn()`.
    pub fn keep(self, keep: &[bool]) -> Modes {
        Modes::of(keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| self.get(i)))
    }
    /// Whether a function with these modes may be used where `want` is expected: each
    /// parameter has the same mode, or is read-only where `want` says `mut` or `own`, since a
    /// function that changes and keeps nothing needs neither right.
    pub fn fits(self, want: Modes) -> bool {
        (0..Modes::MAX).all(|i| self.get(i) == want.get(i) || self.get(i) == ParamMode::Read)
    }
    /// A short mangled form for C names: empty when every parameter is read-only.
    pub fn mangle(self) -> String {
        if self.0 == 0 {
            String::new()
        } else {
            format!("m{:x}_", self.0)
        }
    }
}

/// `fn(A, B): R` with the modes of its parameters. A `void` parameter is no parameter, so
/// `fn(void)` is `fn()`, and a generic `fn(T)` with `T` as `void` takes no argument.
pub fn fn_ty(ps: Vec<Ty>, r: Ty, m: Modes) -> Ty {
    if ps.iter().any(|t| *t == Ty::Void) {
        let keep: Vec<bool> = ps.iter().map(|t| *t != Ty::Void).collect();
        return Ty::Fn(ps.into_iter().filter(|t| *t != Ty::Void).collect(), Box::new(r), m.keep(&keep));
    }
    Ty::Fn(ps, Box::new(r), m)
}

/// `mut ` or `own ` before a parameter's type, as a `fn` type is written.
pub fn mode_prefix(m: ParamMode) -> &'static str {
    match m {
        ParamMode::Read => "",
        ParamMode::Mut => "mut ",
        ParamMode::Own => "own ",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IntKind {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntKind {
    pub fn bits(self) -> u32 {
        match self {
            IntKind::I8 | IntKind::U8 => 8,
            IntKind::I16 | IntKind::U16 => 16,
            IntKind::I32 | IntKind::U32 => 32,
            IntKind::I64 | IntKind::U64 => 64,
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, IntKind::I8 | IntKind::I16 | IntKind::I32 | IntKind::I64)
    }
    pub fn name(self) -> &'static str {
        match self {
            IntKind::I8 => "i8",
            IntKind::I16 => "i16",
            IntKind::I32 => "i32",
            IntKind::I64 => "i64",
            IntKind::U8 => "u8",
            IntKind::U16 => "u16",
            IntKind::U32 => "u32",
            IntKind::U64 => "u64",
        }
    }
    pub fn c_name(self) -> &'static str {
        match self {
            IntKind::I8 => "int8_t",
            IntKind::I16 => "int16_t",
            IntKind::I32 => "int32_t",
            IntKind::I64 => "int64_t",
            IntKind::U8 => "uint8_t",
            IntKind::U16 => "uint16_t",
            IntKind::U32 => "uint32_t",
            IntKind::U64 => "uint64_t",
        }
    }
    pub fn min(self) -> i128 {
        if self.signed() {
            -(1i128 << (self.bits() - 1))
        } else {
            0
        }
    }
    pub fn max(self) -> i128 {
        if self.signed() {
            (1i128 << (self.bits() - 1)) - 1
        } else {
            (1i128 << self.bits()) - 1
        }
    }
    pub fn from_name(s: &str) -> Option<IntKind> {
        Some(match s {
            "i8" => IntKind::I8,
            "i16" => IntKind::I16,
            "i32" => IntKind::I32,
            "i64" => IntKind::I64,
            "u8" => IntKind::U8,
            "u16" => IntKind::U16,
            "u32" => IntKind::U32,
            "u64" => IntKind::U64,
            _ => return None,
        })
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Ty {
    Int(IntKind),
    F32,
    F64,
    Bool,
    Char,
    Void,
    /// The type of an expression that never produces a value, such as a block ending in `return`.
    Never,
    Str,
    String,
    /// The built-in `Error` struct.
    Error,
    Slice(Box<Ty>),
    Array(Box<Ty>, u64),
    List(Box<Ty>),
    Boxed(Box<Ty>),
    Option(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Tuple(Vec<Ty>),
    Struct(usize),
    Enum(usize),
    /// `a..b`, only valid as the iterable of a `for` loop or a slice index.
    Range(Box<Ty>),
    /// A type parameter of a generic function or struct, by its global index.
    Param(u32),
    /// `any Interface`, only behind a `Box`.
    Any(usize),
    /// `fn(A, B): R`: a function or closure value, with the modes of its parameters
    /// (`fn(mut S, own T)`).
    Fn(Vec<Ty>, Box<Ty>, Modes),
    /// `extern fn(A, B): R`: a C function pointer, which may be null; calling one needs `unsafe`.
    CFn(Vec<Ty>, Box<Ty>),
    /// An unfinished iterator chain, such as `items.iter().map(f)`; never a stored value.
    Iter(Box<Ty>),
    /// `shared T` and `shared mut T` (the bool): a strong reference-counted handle.
    Shared(Box<Ty>, bool),
    /// `weak T` and `weak mut T`: a handle that does not keep the object alive.
    Weak(Box<Ty>, bool),
    /// `Task<T>`: an async call or spawned work that produces a `T`.
    Task(Box<Ty>),
    /// `Mutex<T>`: a handle to a value that threads take turns to change.
    Mutex(Box<Ty>),
    /// `Channel<T>`: a handle to a queue that tasks and threads send values through.
    Channel(Box<Ty>),
    /// `RwLock<T>`: a handle to a value that many threads may read at once, or one change.
    RwLock(Box<Ty>),
    /// `Atomic<T>`: a handle to an integer or `bool` that threads read and change with atomic
    /// instructions.
    Atomic(Box<Ty>),
    /// `Map<K, V>`: a hash map that keeps insertion order.
    Map(Box<Ty>, Box<Ty>),
    /// `Set<T>`: a hash set that keeps insertion order.
    Set(Box<Ty>),
    /// `*T`: a raw pointer, never checked.
    Ptr(Box<Ty>),
    /// `Arena`: memory freed all at once by `release()`.
    Arena,
    /// A struct or union from a C header, by its C spelling (`CGRect`, `struct stat`): behind
    /// a pointer, or by value when the header defines it.
    CNamed(String),
    /// `text.to_c()`: an owned, NUL-terminated copy of text for C.
    CString,
    /// The type of an expression that already produced an error. Never reported again.
    Poison,
}

pub const I64: Ty = Ty::Int(IntKind::I64);

impl Ty {
    pub fn is_int(&self) -> bool {
        matches!(self, Ty::Int(_))
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Ty::F32 | Ty::F64)
    }
    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }
    pub fn is_poison(&self) -> bool {
        match self {
            Ty::Poison => true,
            Ty::Slice(t) | Ty::Array(t, _) | Ty::List(t) | Ty::Boxed(t) | Ty::Option(t) | Ty::Range(t) | Ty::Iter(t) | Ty::Shared(t, _) | Ty::Weak(t, _) | Ty::Task(t) | Ty::Mutex(t) | Ty::Channel(t) | Ty::RwLock(t) | Ty::Atomic(t) | Ty::Set(t) | Ty::Ptr(t) => t.is_poison(),
            Ty::Result(a, b) | Ty::Map(a, b) => a.is_poison() || b.is_poison(),
            Ty::Tuple(ts) => ts.iter().any(|t| t.is_poison()),
            Ty::Fn(ps, r, _) | Ty::CFn(ps, r) => ps.iter().any(|t| t.is_poison()) || r.is_poison(),
            _ => false,
        }
    }
    /// `Box<T>?` is a single nullable pointer.
    /// `Box<T>?`, `shared T?` and `weak T?` are a single nullable pointer.
    pub fn is_nullable_ptr_option(&self) -> bool {
        matches!(self, Ty::Option(inner) if inner.is_ptr_like())
    }

    /// Held as one C pointer: `Box<T>` (but not `Box<any I>`), `shared T`, `weak T`.
    pub fn is_ptr_like(&self) -> bool {
        match self {
            Ty::Boxed(b) => !matches!(**b, Ty::Any(_)),
            Ty::Shared(..) | Ty::Weak(..) => true,
            _ => false,
        }
    }

    pub fn has_params(&self) -> bool {
        match self {
            Ty::Param(_) => true,
            Ty::Slice(t) | Ty::Array(t, _) | Ty::List(t) | Ty::Boxed(t) | Ty::Option(t) | Ty::Range(t) | Ty::Iter(t) | Ty::Shared(t, _) | Ty::Weak(t, _) | Ty::Task(t) | Ty::Mutex(t) | Ty::Channel(t) | Ty::RwLock(t) | Ty::Atomic(t) | Ty::Set(t) | Ty::Ptr(t) => t.has_params(),
            Ty::Result(a, b) | Ty::Map(a, b) => a.has_params() || b.has_params(),
            Ty::Tuple(ts) => ts.iter().any(|t| t.has_params()),
            Ty::Fn(ps, r, _) | Ty::CFn(ps, r) => ps.iter().any(|t| t.has_params()) || r.has_params(),
            _ => false,
        }
    }
}

pub trait TypeNames {
    fn struct_name(&self, id: usize) -> &str;
    fn enum_name(&self, id: usize) -> &str;
    fn param_name(&self, id: u32) -> &str;
    fn iface_name(&self, id: usize) -> &str;
}

pub fn show(t: &Ty, names: &dyn TypeNames) -> String {
    match t {
        Ty::Int(k) => k.name().into(),
        Ty::F32 => "f32".into(),
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Char => "char".into(),
        Ty::Void => "void".into(),
        Ty::Never => "never".into(),
        Ty::Str => "str".into(),
        Ty::String => "String".into(),
        Ty::Error => "Error".into(),
        Ty::Slice(e) => format!("[{}]", show(e, names)),
        Ty::Array(e, n) => format!("[{}; {}]", show(e, names), n),
        Ty::List(e) => format!("List<{}>", show(e, names)),
        Ty::Boxed(e) => format!("Box<{}>", show(e, names)),
        Ty::Option(e) => format!("{}?", show(e, names)),
        Ty::Result(v, e) => {
            if **e == Ty::Error {
                format!("Result<{}>", show(v, names))
            } else {
                format!("Result<{}, {}>", show(v, names), show(e, names))
            }
        }
        Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| show(t, names)).collect::<Vec<_>>().join(", ")),
        Ty::Struct(id) => names.struct_name(*id).into(),
        Ty::Enum(id) => names.enum_name(*id).into(),
        Ty::Range(e) => format!("range of {}", show(e, names)),
        Ty::Param(p) => names.param_name(*p).into(),
        Ty::Any(i) => format!("any {}", names.iface_name(*i)),
        Ty::Fn(ps, r, m) => {
            let ps: Vec<String> = ps.iter().enumerate().map(|(i, t)| format!("{}{}", mode_prefix(m.get(i)), show(t, names))).collect();
            if **r == Ty::Void {
                format!("fn({})", ps.join(", "))
            } else {
                format!("fn({}): {}", ps.join(", "), show(r, names))
            }
        }
        Ty::CFn(ps, r) => {
            let ps: Vec<String> = ps.iter().map(|t| show(t, names)).collect();
            if **r == Ty::Void {
                format!("extern fn({})", ps.join(", "))
            } else {
                format!("extern fn({}): {}", ps.join(", "), show(r, names))
            }
        }
        Ty::Iter(e) => format!("iterator of {}", show(e, names)),
        Ty::Shared(e, m) => format!("shared {}{}", if *m { "mut " } else { "" }, show(e, names)),
        Ty::Weak(e, m) => format!("weak {}{}", if *m { "mut " } else { "" }, show(e, names)),
        Ty::Task(e) => format!("Task<{}>", show(e, names)),
        Ty::Mutex(e) => format!("Mutex<{}>", show(e, names)),
        Ty::Channel(e) => format!("Channel<{}>", show(e, names)),
        Ty::RwLock(e) => format!("RwLock<{}>", show(e, names)),
        Ty::Atomic(e) => format!("Atomic<{}>", show(e, names)),
        Ty::Map(k, v) => format!("Map<{}, {}>", show(k, names), show(v, names)),
        Ty::Set(e) => format!("Set<{}>", show(e, names)),
        Ty::Ptr(e) => format!("*{}", show(e, names)),
        Ty::Arena => "Arena".into(),
        Ty::CNamed(n) => format!("c.{}", c_display(n)),
        Ty::CString => "CString".into(),
        Ty::Poison => "?".into(),
    }
}

/// A C struct's name as Uni shows it: `CGRect`, or `stat` for `struct stat`.
pub fn c_display(spelling: &str) -> &str {
    spelling.trim_start_matches("struct ").trim_start_matches("union ")
}
