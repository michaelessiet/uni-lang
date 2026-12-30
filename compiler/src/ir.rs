//! The checked, typed program that the move checker and the C generator work on.
//! Every implicit conversion and every move is an explicit node here.

use crate::ast::{BinOp, ParamMode, UnOp};
use crate::lexer::FmtSpec;
use crate::source::Span;
use crate::types::{IntKind, Ty};

pub type LocalId = usize;
pub type FnId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    /// Owns its value and drops it at the end of its scope.
    Owning,
    /// Refers to data owned elsewhere; never dropped.
    View,
    Param(ParamMode),
    /// A variable of an enclosing function used inside a closure: through a pointer when the
    /// closure is borrowed, or a copy held by the closure when it is owned.
    Capture(bool),
}

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    pub c_name: String,
    pub kind: LocalKind,
    pub mutable: bool,
    /// Held as a C pointer (`mut` parameters, large read-only parameters, `for mut` elements).
    pub by_ref: bool,
    pub decl: Span,
    /// The `const` or `var` keyword, for fixes.
    pub kw: Option<Span>,
    /// What a view local refers to, for the returned-view check.
    pub sources: Vec<ViewSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewSource {
    Param,
    Static,
    Owner(LocalId),
    Temp,
    /// The value of a mutex, reachable only while `lock()` holds it.
    Locked,
    /// Inside a `shared mut` object, which another handle may change.
    SharedMut,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let { local: LocalId, init: Expr },
    /// `const (a, b) = value`; `None` entries are `_`.
    LetTuple { locals: Vec<Option<LocalId>>, init: Expr, owning: bool },
    /// `_ = value`
    Discard(Expr),
    Assign { place: Expr, op: Option<BinOp>, value: Expr, span: Span },
    Expr(Expr),
    If { cond: Cond, then: Block, els: Option<Block> },
    While { cond: Expr, body: Block },
    ForRange { var: Option<LocalId>, kind: IntKind, lo: Expr, hi: Expr, inclusive: bool, step: Option<Expr>, body: Block, span: Span },
    ForEach { index: Option<LocalId>, elem: Option<LocalId>, by_ref: bool, seq: Expr, body: Block },
    /// A loop over text, a map or a set: `first` is the value (the key, for a map) and
    /// `second` a map's value.
    ForSource { source: IterSource, first: Option<LocalId>, second: Option<LocalId>, seq: Expr, body: Block },
    /// Statements in their own scope.
    Block(Block),
    /// `defer expr`: evaluated whenever the enclosing block exits.
    Defer(Expr),
    Match(Box<Match>),
    Return(Option<Expr>),
    /// Waits for a task inside an async function, storing its result in `dest`. After
    /// checking, every `await` in an async function has this form.
    Await { dest: Option<LocalId>, task: Expr },
    Break,
    Continue,
    Assert(Expr, Span),
}

#[derive(Clone, Debug)]
pub enum Cond {
    Bool(Expr),
    /// `if const x = optional`
    Some { local: Option<LocalId>, opt: Expr },
}

#[derive(Clone, Debug)]
pub struct Match {
    pub scrut: Expr,
    pub arms: Vec<Arm>,
    pub ty: Ty,
    /// A pattern binds with `mut`, so the scrutinee is matched in place.
    pub by_ref: bool,
    /// The rest of a chain after `a?`, as in `m.lock().names.get(k)?.copy()`: what the scrutinee
    /// locks is held until the chain has its value, not only until the scrutinee has.
    pub chain: bool,
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pats: Vec<Pat>,
    /// Tested after the patterns match and bind; the arm runs only when it is true.
    pub guard: Option<Expr>,
    pub body: ArmBody,
}

#[derive(Clone, Debug)]
pub enum ArmBody {
    Expr(Expr),
    Block(Block),
}

#[derive(Clone, Debug)]
pub enum Pat {
    Wild,
    Bind(LocalId),
    Int(i128),
    Char(u32),
    Str(String),
    Bool(bool),
    Variant { enum_id: usize, index: usize, args: Vec<Pat> },
    Some(Box<Pat>),
    None,
    Ok(Box<Pat>),
    Err(Box<Pat>),
    Tuple(Vec<Pat>),
    /// A pattern for the value inside a `Box<T>`: `Leaf` against a `Box<Tree>`.
    Deref(Box<Pat>),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Ty,
    pub span: Span,
}

/// The order the values of a call, a struct literal or a variant are worked out in, as
/// indexes into its list of values, which is in the order of the parameters or fields. Named
/// arguments and fields are worked out in the order they are written, and those left to
/// their defaults after them (SPEC.md section 6). Empty when it is the order of the list.
pub type Order = Vec<usize>;

/// The order for values written as `written` (indexes into a list of `n`), the others after
/// them in the order of the list: empty when that is the order of the list.
pub fn order_of(written: &[usize], n: usize) -> Order {
    let mut order: Vec<usize> = vec![];
    for &i in written.iter().chain(&(0..n).collect::<Vec<_>>()) {
        if i < n && !order.contains(&i) {
            order.push(i);
        }
    }
    if order.iter().enumerate().all(|(k, &i)| k == i) {
        return vec![];
    }
    order
}

/// `items` in the order `order` says they are worked out in.
pub fn in_order<'a, T>(items: &'a [T], order: &[usize]) -> Vec<&'a T> {
    if order.is_empty() {
        return items.iter().collect();
    }
    order.iter().map(|&i| &items[i]).collect()
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub expr: Expr,
    pub mode: ParamMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coerce {
    Some,
    Ok,
    Err,
    /// `String` to `str`
    StrView,
    /// `List<T>` to `[T]`
    ListSlice,
    /// `[T; N]` to `[T]`
    ArraySlice,
    /// `[String]` to `[str]`, or `[List<T>]` to `[[T]]`, for a call: a temporary array of
    /// views of the elements, freed when the statement ends.
    Views,
    /// `Box<T>` to `T`
    BoxDeref,
    /// `Box<T>` to `Box<any I>`
    ToAny(usize),
    /// `shared T` to the `T` it holds
    SharedDeref,
    /// The index of `x.get_unchecked(i)`, or the start of `x.get_unchecked(a..b)`: the same
    /// `i64`, marking the `Index` or `SliceRange` it is part of as one a release build does not
    /// check. Every other build checks it as it checks `x[i]`.
    Unchecked,
    /// A `fn` value used where a `fn` type gives some of its read-only parameters as `mut` or
    /// `own` (SPEC.md section 8): a new value that calls it, reading the place it is given or
    /// dropping the value it is given after the call. With `true` it owns the value it wraps,
    /// which was moved into it; otherwise it only uses it, while the statement runs.
    FnModes(bool),
}

impl Builtin {
    /// `m.lock()`, `l.read()` and `l.write()`: a place held locked until its statement ends.
    pub fn is_lock(self) -> bool {
        matches!(self, Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite)
    }

    /// `text.trim()` and the others that give a part of the text they are called on, as a view
    /// of it: the text cannot change while the part is used.
    pub fn is_text_part(self) -> bool {
        matches!(self, Builtin::StrTrim | Builtin::StrStripPrefix | Builtin::StrStripSuffix | Builtin::StrSplitOnce | Builtin::StrTakeChars)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// `__objc<R>(c"op", args...)`: a call into the Objective-C runtime (`objc.rs`).
    Objc,
    Print,
    Eprint,
    Panic,
    IsOk,
    IsError,
    IsSome,
    IsNone,
    Copy,
    Parse,
    MathSqrt,
    MathAbs,
    MathFloor,
    MathCeil,
    MathRound,
    MathPow,
    MathSin,
    MathCos,
    MathTan,
    MathAtan2,
    MathExp,
    MathLn,
    MathMin,
    MathMax,
    MathClamp,
    OsArgs,
    BoxNew,
    ListNew,
    ListWithCapacity,
    ListFilled,
    ListPush,
    ListPop,
    ListClear,
    ListContains,
    ListIndexOf,
    ListTruncate,
    ListReverse,
    ListSwap,
    ListInsert,
    ListRemove,
    ListSort,
    ListSortBy,
    ListRetain,
    WeakGet,
    RefCount,
    Same,
    Spawn,
    Sleep,
    SleepBlocking,
    /// `task.wait()`
    TaskWait,
    TaskDetach,
    /// `Mutex.new(value)`
    MutexNew,
    /// `m.lock()`: the value's place, held until the expression that uses it is done.
    MutexLock,
    ChanNew,
    ChanSend,
    /// `ch.receive()`: a task giving `T?`.
    ChanReceive,
    ChanReceiveBlocking,
    ChanTryReceive,
    ChanClose,
    /// `ch.receive_timeout(ms)`: a task giving `Result<T?>`, an error when no value came in time.
    ChanReceiveTimeout,
    /// `ch.receive_timeout_blocking(ms)`: `Result<T?>`, stopping the thread.
    ChanReceiveTimeoutBlocking,
    ChanIsClosed,
    /// `select` in async code: a task giving the index of the first of its arguments, tasks
    /// held in variables, to finish.
    SelectFirst,
    /// `select` outside async code: pairs of a channel and a `mut` place for its `T?`, then the
    /// milliseconds of the time limit if there is one. Waits for the first value and gives the
    /// index of its pair, or the number of pairs when the time ran out.
    SelectBlocking,
    /// `RwLock.new(value)`
    RwLockNew,
    /// `l.read()`: the value's place, to read, shared with other readers until the
    /// expression that uses it is done.
    RwLockRead,
    /// `l.write()`: the value's place, held alone until the expression that uses it is done.
    RwLockWrite,
    /// `Atomic.new(value)`
    AtomicNew,
    AtomicLoad,
    AtomicStore,
    AtomicSwap,
    /// `a.compare_exchange(expected, new)`: whether the value was `expected`, and is now `new`.
    AtomicCompareExchange,
    AtomicFetchAdd,
    AtomicFetchSub,
    AtomicFetchMax,
    AtomicFetchMin,
    NowMs,
    NowUs,
    /// `dev.keep(value)` and `dev.checkpoint()`: for `uni dev`, and nothing otherwise.
    DevKeep,
    /// `bench.keep(value)`: the value, kept from the optimizer.
    BenchKeep,
    DevCheckpoint,
    TaskCancel,
    TaskIsDone,
    StringNew,
    StringPush,
    StringPushChar,
    StringClear,
    StrIsEmpty,
    StrStartsWith,
    StrEndsWith,
    StrContains,
    StrContainsChar,
    StrFind,
    StrRfind,
    StrTrim,
    StrStripPrefix,
    StrStripSuffix,
    StrSplitOnce,
    StrTakeChars,
    StrShorten,
    StrIsCharBoundary,
    StrFloorCharBoundary,
    StrCeilCharBoundary,
    StrToUpper,
    StrReplace,
    StrRepeat,
    /// `items.join(sep)` on a slice of text.
    StrJoin,
    ListExtend,
    StrToLower,
    /// `Map<K, V>.new()` and `Set<T>.new()`
    MapNew,
    /// A literal: key and value pairs for a map, elements for a set.
    MapLit,
    /// `map.get(key)`: a copy of the value, or a view of it when it is owned.
    MapGet,
    /// `map.get_or_insert(key, default)`: the value's place.
    MapSlot,
    /// `map.remove(key)`: the value, if it was there.
    MapRemove,
    /// `contains` on maps and sets.
    MapContains,
    /// `clear` on maps and sets.
    MapClear,
    SetInsert,
    SetRemove,
    /// `alloc<T>(count)`: the result type says `T`.
    Alloc,
    Free,
    /// `size_of<T>()`: the argument is a `null` of type `*T`.
    SizeOf,
    ArenaNew,
    /// `arena.alloc<T>(count)`
    ArenaAlloc,
    ArenaRelease,
    /// A function of the `io`, `fs`, `os` or `process` modules.
    Std(StdFn),
    /// `list.first()` and `list.last()`: a view of the element, if there is one.
    ListFirst,
    ListLast,
    /// `text.to_c()`
    ToC,
    /// `cstring.ptr`
    CStringPtr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdFn {
    IoReadLine,
    IoReadAll,
    IoWrite,
    IoEwrite,
    IoFlush,
    FsReadText,
    FsReadBytes,
    FsWriteText,
    FsWriteBytes,
    FsAppendText,
    FsExists,
    FsIsDir,
    FsListDir,
    FsCreateDir,
    FsRemove,
    FsRename,
    OsEnv,
    OsExit,
    TestingSkip,
    OsCwd,
    OsHome,
    OsCaches,
    OsDocuments,
    OsPeakMemory,
    ProcessRun,
    ProcessOutput,
    StringFromUtf8,
    StringFromUtf8Lossy,
    SysRandomU64,
    SysSecureRandom,
    SysUnixMs,
    SysProcessRandom,
    SysProcessCounter,
    SysOsType,
    SysF64Bits,
    SysF64FromBits,
    SysUtcOffset,
    SysFileOpen,
    SysFileRead,
    SysFileWrite,
    SysFileWriteBytes,
    SysFileSeek,
    SysFileSync,
    SysFileTruncate,
    SysFileLock,
    SysFileStat,
    SysFileChmod,
    SysFileSymlink,
    SysFileReadLink,
    SysFileRealPath,
    SysFileClose,
    SysFileCopy,
    SysFileRemoveAll,
    SysTempMake,
    SysPid,
    /// `sys.contain_panic(task, fallback)`: checked and generated on its own, since it takes
    /// a task of any type.
    SysContainPanic,
    SysSignalNumber,
    SysSignalListen,
    SysSignalAdd,
    SysSignalClose,
    SysSignalPoll,
    SysWatchBackend,
    SysWatchOpen,
    SysWatchRead,
    SysWatchReadAsync,
    SysWatchClose,
    SysWatchFree,
    SysSignalSet,
    SysSignalSend,
    SysTcpConnect,
    SysTcpListen,
    SysTcpAccept,
    SysLocalPort,
    SysRead,
    SysWrite,
    SysWriteBytes,
    SysClose,
    SysShutdownWrite,
    SysIdle,
    SysTlsFd,
    SysShutdown,
    SysStopListening,
    SysTlsConnect,
    SysTlsConnectUnverified,
    SysTlsServer,
    SysTlsServerFree,
    SysTlsServerAlpn,
    SysTlsAlpn,
    SysTlsAccept,
    SysConnectAsync,
    SysAcceptAsync,
    SysReadAsync,
    SysWriteAsync,
    SysWriteBytesAsync,
    SysWritePartsAsync,
    SysTlsConnectAsync,
    SysTlsConnectUnverifiedAsync,
    SysTlsAcceptAsync,
    SysTlsConnectChecked,
    SysTlsConnectCheckedAsync,
    SysSqliteOpen,
    SysSqliteClose,
    SysSqlitePrepare,
    SysSqliteTail,
    SysSqliteParamCount,
    SysSqliteBindNull,
    SysSqliteBindInt,
    SysSqliteBindReal,
    SysSqliteBindText,
    SysSqliteBindBlob,
    SysSqliteStep,
    SysSqliteColumnCount,
    SysSqliteColumnName,
    SysSqliteColumnType,
    SysSqliteColumnInt,
    SysSqliteColumnReal,
    SysSqliteColumnText,
    SysSqliteColumnBlob,
    SysSqliteFinalize,
    SysSqliteChanges,
    SysSqliteLastId,
    SysProcSpawn,
    SysProcWait,
    SysProcTryWait,
    SysProcKill,
    SysProcKillGroup,
    SysProcGroupAlive,
    SysProcWaitAsync,
    SysProcCollect,
    SysProcAbandon,
    SysProcForget,
    SysProcTake,
    SysZlibNew,
    SysZlibFeed,
    SysZlibEnd,
    SysZlibLimit,
}

#[derive(Clone, Debug)]
pub struct ClosureLit {
    pub fid: FnId,
    /// The enclosing function's type parameters, so the closure is instantiated with it.
    pub targs: Vec<Ty>,
    /// One value per capture, in the closure function's capture order: the captured place when
    /// borrowed, the value moved or copied in when owned.
    pub captures: Vec<Expr>,
    pub owned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    Map,
    Filter,
    Enumerate,
    /// The first `n` values, and what is left after them. `body` is `n`, worked out once,
    /// after what the chain iterates and before its first value.
    Take,
    Skip,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub kind: StageKind,
    /// The closure's parameter, bound to the current value.
    pub param: Option<LocalId>,
    pub body: Option<Expr>,
    /// The type of the values leaving this stage.
    pub ty: Ty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkKind {
    ToList,
    Sum,
    Count,
    Any,
    All,
    /// The first value, as an optional; `find` is a `Filter` and this.
    First,
    Last,
    /// How many values came before the first for which `body` holds.
    Position,
}

/// Where an iterator's values come from.
#[derive(Clone, Debug)]
pub enum IterSource {
    /// The elements of a list, array or slice.
    Seq,
    /// Pieces of text between separators, as views.
    Split(Box<Expr>),
    Lines,
    Chars,
    Bytes,
    MapKeys,
    MapValues,
    /// `(key, value)` tuples.
    MapEntries,
    SetItems,
}

#[derive(Clone, Debug)]
pub struct IterLoop {
    pub source: IterSource,
    pub seq: Expr,
    pub stages: Vec<Stage>,
    pub sink: Option<SinkKind>,
    pub param: Option<LocalId>,
    pub body: Option<Expr>,
}

impl IterLoop {
    /// Whether the chain gives one of the values it iterates, still where it is, rather than a
    /// new one: `names.iter().find(...)`, as `names.first()` does.
    pub fn gives_view(&self) -> bool {
        matches!(self.sink, Some(SinkKind::First | SinkKind::Last)) && self.stages.iter().all(|s| s.kind != StageKind::Map)
    }

    /// The counts of `take` and `skip`, which are worked out before the loop.
    pub fn counts(&self) -> impl Iterator<Item = &Expr> {
        self.stages.iter().filter(|s| s.kind.counts()).filter_map(|s| s.body.as_ref())
    }
}

impl StageKind {
    pub fn counts(self) -> bool {
        matches!(self, StageKind::Take | StageKind::Skip)
    }
}

#[derive(Clone, Debug)]
pub enum IPart {
    Lit(String),
    Expr(Expr, Option<FmtSpec>),
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(i128),
    Float(String),
    Bool(bool),
    Char(u32),
    /// A `str` literal.
    StrLit(String),
    /// A `String` made from a literal: points at static data and does not allocate.
    StringLit(String),
    /// String interpolation; produces a `String`.
    Interp(Vec<IPart>),
    Local(LocalId),
    MathConst(&'static str),
    Field(Box<Expr>, usize),
    /// `.message` of the built-in `Error`.
    ErrorMessage(Box<Expr>),
    TupleField(Box<Expr>, usize),
    Len(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// `a[lo..hi]`; the bool is `..=`.
    SliceRange(Box<Expr>, Box<Expr>, Box<Expr>, bool),
    /// A call; the types are the function's type arguments, empty when it is not generic.
    /// The arguments are in the order of the parameters; the last list is the order they
    /// are worked out in (see `Order`).
    Call(FnId, Vec<Ty>, Vec<Arg>, Order),
    /// A method of an interface called on a type parameter; resolved during monomorphization.
    IfaceCall(String, Vec<Arg>, Order),
    /// A method of an interface called through `Box<any I>`, by method index.
    DynCall(usize, usize, Vec<Arg>, Order),
    Builtin(Builtin, Vec<Arg>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>),
    Coerce(Coerce, Box<Expr>),
    /// Takes the value out of an owning place; the place becomes unusable.
    Move(Box<Expr>),
    /// `x?`: the success value, or an early return. The second part, when there is one,
    /// converts the error to the function's error type; it holds one `TryErr`.
    Try(Box<Expr>, Option<Box<Expr>>),
    /// Inside the conversion of a `Try`: the error being passed on, owned by the `Try`.
    TryErr,
    /// `x!`
    Unwrap(Box<Expr>),
    /// `a ?? b`; the bool is true when the result is a view into `a` or `b`.
    Coalesce(Box<Expr>, Box<Expr>, bool),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Match(Box<Match>),
    /// Statements followed by an optional value.
    Block(Box<Block>, Option<Box<Expr>>),
    /// A struct literal: the values in the order of the fields, and the order they are
    /// worked out in (see `Order`).
    StructLit(usize, Vec<Expr>, Order),
    /// A variant of an enum: the values in the order of its fields, and the order they are
    /// worked out in (see `Order`).
    Variant(usize, usize, Vec<Expr>, Order),
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    ListLit(Vec<Expr>),
    NoneLit,
    ErrorNew(Box<Expr>),
    Range(Box<Expr>, Box<Expr>),
    /// `shared value`: moves the value into a new reference-counted allocation.
    SharedNew(Box<Expr>),
    /// `weak handle`
    WeakNew(Box<Expr>),
    /// Another handle to the same object; the bool is true while it may still become a move
    /// (the source is never used again), decided once the function is checked.
    HandleCopy(Box<Expr>, bool),
    /// `await task`; replaced by `Stmt::Await` before code generation.
    Await(Box<Expr>),
    /// `&place`
    AddrOf(Box<Expr>),
    /// `pointer.*`
    Deref(Box<Expr>),
    /// `null`, of the pointer type it is used as
    Null,
    /// The empty value of its type, as a variable holds after its value was moved away:
    /// dropping it does nothing. It starts a compiler-made variable that branches assign.
    Empty,
    /// `c"text"`
    CStr(String),
    /// A function from an imported C header; calls are written exactly as in C.
    CCall(String, Vec<Arg>),
    /// A constant (or variable) from an imported C header.
    CValue(String),
    /// A closure literal, lifted into its own function.
    Closure(Box<ClosureLit>),
    /// A named function used as a `fn` value, with its type arguments.
    FnRef(FnId, Vec<Ty>),
    /// A function as a C function pointer (an `extern fn` type): the function itself for an
    /// `extern fn`, otherwise a C function that calls it with C's conventions.
    CFnRef(FnId),
    /// A call through a `fn` value. Each argument is passed in the mode the value's `fn` type
    /// gives its parameter: read-only, `mut` (the place, by address) or `own` (moved).
    CallValue(Box<Expr>, Vec<Expr>),
    /// An iterator chain: unfinished while `sink` is `None`, otherwise one loop producing a value.
    Iter(Box<IterLoop>),
    /// Code generation only: a value already evaluated into a C temporary (a pointer when the
    /// first bool is set). The second is set when it is a new value its use takes; otherwise it
    /// is a read-only copy of something that is dropped elsewhere.
    Hoisted(String, bool, bool),
    Poison,
}

impl Expr {
    pub fn poison(span: Span) -> Expr {
        Expr { kind: ExprKind::Poison, ty: Ty::Poison, span }
    }
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct StructDef {
    /// The name as written, without type arguments; used when printing values.
    pub name: String,
    /// The C identifier: `Stack_String` for `Stack<String>`.
    pub c_name: String,
    pub fields: Vec<Field>,
    /// For a generic struct: the template and type arguments of this instance.
    pub template: Option<(usize, Vec<Ty>)>,
    /// The type parameters of a template.
    pub tparams: Vec<u32>,
    pub methods: std::collections::HashMap<String, FnId>,
    /// `implements Display`: printed with its `display` method, found by monomorphization.
    pub display: bool,
    pub display_fn: Option<FnId>,
    /// `fn drop(mut self)` and, with it, `fn copy(self)`: found by monomorphization.
    pub drop_fn: Option<FnId>,
    pub copy_fn: Option<FnId>,
}

impl StructDef {
    /// Declares `drop`: an owned type, whatever its fields, that runs it when it is dropped.
    pub fn has_drop(&self) -> bool {
        self.methods.contains_key("drop")
    }

    /// Whether this struct has unresolved type parameters and is never emitted.
    pub fn is_abstract(&self) -> bool {
        self.fields.iter().any(|f| f.ty.has_params()) || self.template.as_ref().map(|(_, a)| a.iter().any(|t| t.has_params())).unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
pub struct IfaceMethod {
    pub name: String,
    pub params: Vec<(ParamMode, Ty)>,
    pub ret: Ty,
    /// How the method takes `self`; with `own self`, the value leaves its box.
    pub self_mode: ParamMode,
}

#[derive(Clone, Debug)]
pub struct IfaceDef {
    pub name: String,
    pub methods: Vec<IfaceMethod>,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    /// The C name; for an instance of a generic enum, set by monomorphization.
    pub name: String,
    /// As for structs: the template and type arguments of an instance, and a template's
    /// type parameters.
    pub template: Option<(usize, Vec<Ty>)>,
    pub tparams: Vec<u32>,
    pub variants: Vec<VariantDef>,
    pub methods: std::collections::HashMap<String, FnId>,
    pub display: bool,
    pub display_fn: Option<FnId>,
    pub drop_fn: Option<FnId>,
    pub copy_fn: Option<FnId>,
}

impl EnumDef {
    /// A C `enum`: no variant holds a value, and there is no `drop` to run.
    pub fn is_plain(&self) -> bool {
        self.variants.iter().all(|v| v.fields.is_empty()) && !self.has_drop()
    }
    pub fn has_drop(&self) -> bool {
        self.methods.contains_key("drop")
    }
    /// A generic enum's template, or an instance whose arguments are still parameters.
    pub fn is_abstract(&self) -> bool {
        !self.tparams.is_empty() || self.template.as_ref().map(|(_, a)| a.iter().any(|t| t.has_params())).unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub c_name: String,
    pub params: Vec<LocalId>,
    pub ret: Ty,
    pub locals: Vec<Local>,
    pub body: Block,
    pub reorder: bool,
    pub noinline: bool,
    pub inline: bool,
    pub is_test: Option<String>,
    /// Type parameters; a function with any is a template, instantiated by `mono.rs`.
    pub tparams: Vec<u32>,
    /// Returns `&T`: a view of data its arguments refer to.
    pub ret_ref: bool,
    /// For a lifted closure: its capture locals and whether each is held by pointer.
    pub closure: Option<Vec<(LocalId, bool)>>,
    /// An `async fn`: compiled to a state machine; calling it returns a `Task`.
    pub is_async: bool,
    /// An `extern fn`: a C function with no body, called through its own C declaration.
    pub is_extern: bool,
    /// `@export`: the C symbol of the function with C's conventions that calls this one.
    pub export: Option<String>,
    /// Where it is written: its name, or a closure's start. A debug build compiles each
    /// file's functions as a C file of their own (`units.rs`).
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    pub fns: Vec<Function>,
    pub tests: Vec<FnId>,
    /// Those of the tests marked `@skip_waits`.
    pub skip_waits: Vec<FnId>,
    /// `@bench` functions of the entry file, run by `uni bench`.
    pub benches: Vec<FnId>,
    pub main: Option<FnId>,
    pub interfaces: Vec<IfaceDef>,
    pub param_names: Vec<String>,
    /// For each concrete type boxed as `any I`: the functions implementing `I`'s methods, in order.
    /// Filled in by monomorphization.
    pub vtables: Vec<(Ty, usize, Vec<FnId>)>,
    /// A generic method that implements an interface's method: its own type arguments that
    /// make it match, after those of its type.
    pub method_targs: std::collections::HashMap<FnId, Vec<Ty>>,
    /// Uses `async`, `spawn` or `time`, so the async runtime is linked in.
    pub uses_async: bool,
    /// `import c` headers, included by the generated C, and libraries to link.
    pub c_headers: Vec<String>,
    pub c_links: Vec<String>,
    /// The structs and unions the C headers define, by their C spelling, with the fields Uni
    /// can reach, for field access and printing.
    pub c_records: std::collections::HashMap<String, Vec<(String, Ty)>>,
    /// For each C function of the headers, the C spelling of its function pointer parameters
    /// (`cimport::Probed::fn_params`).
    pub c_fn_params: std::collections::HashMap<String, Vec<Option<String>>>,
}

impl crate::types::TypeNames for Program {
    fn struct_name(&self, id: usize) -> &str {
        &self.structs[id].name
    }
    fn enum_name(&self, id: usize) -> &str {
        &self.enums[id].name
    }
    fn param_name(&self, id: u32) -> &str {
        &self.param_names[id as usize]
    }
    fn iface_name(&self, id: usize) -> &str {
        &self.interfaces[id].name
    }
}

/// Calls `f` on every expression of a block, children before parents.
pub fn walk_block_mut(b: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
    for s in &mut b.stmts {
        walk_stmt_mut(s, f);
    }
}

pub fn walk_stmt_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Expr)) {
    match s {
        Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } => walk_expr_mut(init, f),
        Stmt::Discard(e) | Stmt::Expr(e) | Stmt::Assert(e, _) => walk_expr_mut(e, f),
        Stmt::Assign { place, value, .. } => {
            walk_expr_mut(place, f);
            walk_expr_mut(value, f);
        }
        Stmt::If { cond, then, els } => {
            match cond {
                Cond::Bool(e) => walk_expr_mut(e, f),
                Cond::Some { opt, .. } => walk_expr_mut(opt, f),
            }
            walk_block_mut(then, f);
            if let Some(e) = els {
                walk_block_mut(e, f);
            }
        }
        Stmt::While { cond, body } => {
            walk_expr_mut(cond, f);
            walk_block_mut(body, f);
        }
        Stmt::ForRange { lo, hi, step, body, .. } => {
            walk_expr_mut(lo, f);
            walk_expr_mut(hi, f);
            if let Some(s) = step {
                walk_expr_mut(s, f);
            }
            walk_block_mut(body, f);
        }
        Stmt::ForEach { seq, body, .. } => {
            walk_expr_mut(seq, f);
            walk_block_mut(body, f);
        }
        Stmt::ForSource { source, seq, body, .. } => {
            if let IterSource::Split(sep) = source {
                walk_expr_mut(sep, f);
            }
            walk_expr_mut(seq, f);
            walk_block_mut(body, f);
        }
        Stmt::Block(b) => walk_block_mut(b, f),
        Stmt::Defer(e) => walk_expr_mut(e, f),
        Stmt::Match(m) => walk_match_mut(m, f),
        Stmt::Return(e) => {
            if let Some(e) = e {
                walk_expr_mut(e, f);
            }
        }
        Stmt::Await { task, .. } => walk_expr_mut(task, f),
        Stmt::Break | Stmt::Continue => {}
    }
}

fn walk_match_mut(m: &mut Match, f: &mut dyn FnMut(&mut Expr)) {
    walk_expr_mut(&mut m.scrut, f);
    for arm in &mut m.arms {
        if let Some(g) = &mut arm.guard {
            walk_expr_mut(g, f);
        }
        match &mut arm.body {
            ArmBody::Expr(e) => walk_expr_mut(e, f),
            ArmBody::Block(b) => walk_block_mut(b, f),
        }
    }
}

/// The expressions directly inside `e`, in order; the arms of a `match` and the statements
/// of a block are left out.
pub fn children(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::Interp(parts) => parts.iter().filter_map(|p| if let IPart::Expr(x, _) = p { Some(x) } else { None }).collect(),
        ExprKind::Field(b, _)
        | ExprKind::ErrorMessage(b)
        | ExprKind::TupleField(b, _)
        | ExprKind::Len(b)
        | ExprKind::Unary(_, b)
        | ExprKind::Cast(b)
        | ExprKind::Coerce(_, b)
        | ExprKind::Move(b)
        | ExprKind::Try(b, None)
        | ExprKind::Unwrap(b)
        | ExprKind::SharedNew(b)
        | ExprKind::WeakNew(b)
        | ExprKind::HandleCopy(b, _)
        | ExprKind::Await(b)
        | ExprKind::AddrOf(b)
        | ExprKind::Deref(b)
        | ExprKind::ErrorNew(b) => vec![b],
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Range(a, b) | ExprKind::Coalesce(a, b, _) | ExprKind::Try(a, Some(b)) => vec![a, b],
        ExprKind::SliceRange(a, b, c, _) | ExprKind::If(a, b, c) => vec![a, b, c],
        ExprKind::Call(_, _, args, _) | ExprKind::Builtin(_, args) | ExprKind::IfaceCall(_, args, _) | ExprKind::DynCall(_, _, args, _) | ExprKind::CCall(_, args) => args.iter().map(|a| &a.expr).collect(),
        ExprKind::Closure(c) => c.captures.iter().collect(),
        ExprKind::CallValue(callee, args) => std::iter::once(&**callee).chain(args.iter()).collect(),
        ExprKind::Iter(l) => {
            let mut out: Vec<&Expr> = vec![&l.seq];
            if let IterSource::Split(sep) = &l.source {
                out.push(sep);
            }
            out.extend(l.stages.iter().filter_map(|s| s.body.as_ref()));
            out.extend(l.body.as_ref());
            out
        }
        ExprKind::Match(m) => vec![&m.scrut],
        ExprKind::Block(_, tail) => tail.iter().map(|t| &**t).collect(),
        ExprKind::StructLit(_, items, _) | ExprKind::Variant(_, _, items, _) | ExprKind::Tuple(items) | ExprKind::Array(items) | ExprKind::ListLit(items) => items.iter().collect(),
        _ => vec![],
    }
}

pub fn walk_expr_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        ExprKind::Interp(parts) => {
            for p in parts {
                if let IPart::Expr(x, _) = p {
                    walk_expr_mut(x, f);
                }
            }
        }
        ExprKind::Field(b, _)
        | ExprKind::ErrorMessage(b)
        | ExprKind::TupleField(b, _)
        | ExprKind::Len(b)
        | ExprKind::Unary(_, b)
        | ExprKind::Cast(b)
        | ExprKind::Coerce(_, b)
        | ExprKind::Move(b)
        | ExprKind::Try(b, None)
        | ExprKind::Unwrap(b)
        | ExprKind::SharedNew(b)
        | ExprKind::WeakNew(b)
        | ExprKind::HandleCopy(b, _)
        | ExprKind::Await(b)
        | ExprKind::AddrOf(b)
        | ExprKind::Deref(b)
        | ExprKind::ErrorNew(b) => walk_expr_mut(b, f),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Range(a, b) | ExprKind::Coalesce(a, b, _) | ExprKind::Try(a, Some(b)) => {
            walk_expr_mut(a, f);
            walk_expr_mut(b, f);
        }
        ExprKind::SliceRange(a, b, c, _) | ExprKind::If(a, b, c) => {
            walk_expr_mut(a, f);
            walk_expr_mut(b, f);
            walk_expr_mut(c, f);
        }
        ExprKind::Call(_, _, args, _) | ExprKind::Builtin(_, args) | ExprKind::IfaceCall(_, args, _) | ExprKind::DynCall(_, _, args, _) | ExprKind::CCall(_, args) => {
            for a in args {
                walk_expr_mut(&mut a.expr, f);
            }
        }
        ExprKind::Closure(c) => {
            for x in &mut c.captures {
                walk_expr_mut(x, f);
            }
        }
        ExprKind::CallValue(callee, args) => {
            walk_expr_mut(callee, f);
            for a in args {
                walk_expr_mut(a, f);
            }
        }
        ExprKind::Iter(l) => {
            if let IterSource::Split(sep) = &mut l.source {
                walk_expr_mut(sep, f);
            }
            walk_expr_mut(&mut l.seq, f);
            for s in &mut l.stages {
                if let Some(b) = &mut s.body {
                    walk_expr_mut(b, f);
                }
            }
            if let Some(b) = &mut l.body {
                walk_expr_mut(b, f);
            }
        }
        ExprKind::Match(m) => walk_match_mut(m, f),
        ExprKind::Block(b, tail) => {
            walk_block_mut(b, f);
            if let Some(t) = tail {
                walk_expr_mut(t, f);
            }
        }
        ExprKind::StructLit(_, items, _) | ExprKind::Variant(_, _, items, _) | ExprKind::Tuple(items) | ExprKind::Array(items) | ExprKind::ListLit(items) => {
            for i in items {
                walk_expr_mut(i, f);
            }
        }
        _ => {}
    }
    f(e);
}

/// Calls `f` on every expression of a block, children before parents, without changing it:
/// `walk_block_mut` for reading, with no copy of the block to walk.
pub fn walk_block(b: &Block, f: &mut dyn FnMut(&Expr)) {
    for s in &b.stmts {
        walk_stmt(s, f);
    }
}

pub fn walk_stmt(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } => walk_expr(init, f),
        Stmt::Discard(e) | Stmt::Expr(e) | Stmt::Assert(e, _) => walk_expr(e, f),
        Stmt::Assign { place, value, .. } => {
            walk_expr(place, f);
            walk_expr(value, f);
        }
        Stmt::If { cond, then, els } => {
            match cond {
                Cond::Bool(e) => walk_expr(e, f),
                Cond::Some { opt, .. } => walk_expr(opt, f),
            }
            walk_block(then, f);
            if let Some(e) = els {
                walk_block(e, f);
            }
        }
        Stmt::While { cond, body } => {
            walk_expr(cond, f);
            walk_block(body, f);
        }
        Stmt::ForRange { lo, hi, step, body, .. } => {
            walk_expr(lo, f);
            walk_expr(hi, f);
            if let Some(s) = step {
                walk_expr(s, f);
            }
            walk_block(body, f);
        }
        Stmt::ForEach { seq, body, .. } => {
            walk_expr(seq, f);
            walk_block(body, f);
        }
        Stmt::ForSource { source, seq, body, .. } => {
            if let IterSource::Split(sep) = source {
                walk_expr(sep, f);
            }
            walk_expr(seq, f);
            walk_block(body, f);
        }
        Stmt::Block(b) => walk_block(b, f),
        Stmt::Defer(e) => walk_expr(e, f),
        Stmt::Match(m) => walk_match(m, f),
        Stmt::Return(e) => {
            if let Some(e) = e {
                walk_expr(e, f);
            }
        }
        Stmt::Await { task, .. } => walk_expr(task, f),
        Stmt::Break | Stmt::Continue => {}
    }
}

fn walk_match(m: &Match, f: &mut dyn FnMut(&Expr)) {
    walk_expr(&m.scrut, f);
    for arm in &m.arms {
        if let Some(g) = &arm.guard {
            walk_expr(g, f);
        }
        match &arm.body {
            ArmBody::Expr(e) => walk_expr(e, f),
            ArmBody::Block(b) => walk_block(b, f),
        }
    }
}

pub fn walk_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Interp(parts) => {
            for p in parts {
                if let IPart::Expr(x, _) = p {
                    walk_expr(x, f);
                }
            }
        }
        ExprKind::Field(b, _)
        | ExprKind::ErrorMessage(b)
        | ExprKind::TupleField(b, _)
        | ExprKind::Len(b)
        | ExprKind::Unary(_, b)
        | ExprKind::Cast(b)
        | ExprKind::Coerce(_, b)
        | ExprKind::Move(b)
        | ExprKind::Try(b, None)
        | ExprKind::Unwrap(b)
        | ExprKind::SharedNew(b)
        | ExprKind::WeakNew(b)
        | ExprKind::HandleCopy(b, _)
        | ExprKind::Await(b)
        | ExprKind::AddrOf(b)
        | ExprKind::Deref(b)
        | ExprKind::ErrorNew(b) => walk_expr(b, f),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Range(a, b) | ExprKind::Coalesce(a, b, _) | ExprKind::Try(a, Some(b)) => {
            walk_expr(a, f);
            walk_expr(b, f);
        }
        ExprKind::SliceRange(a, b, c, _) | ExprKind::If(a, b, c) => {
            walk_expr(a, f);
            walk_expr(b, f);
            walk_expr(c, f);
        }
        ExprKind::Call(_, _, args, _) | ExprKind::Builtin(_, args) | ExprKind::IfaceCall(_, args, _) | ExprKind::DynCall(_, _, args, _) | ExprKind::CCall(_, args) => {
            for a in args {
                walk_expr(&a.expr, f);
            }
        }
        ExprKind::Closure(c) => {
            for x in &c.captures {
                walk_expr(x, f);
            }
        }
        ExprKind::CallValue(callee, args) => {
            walk_expr(callee, f);
            for a in args {
                walk_expr(a, f);
            }
        }
        ExprKind::Iter(l) => {
            if let IterSource::Split(sep) = &l.source {
                walk_expr(sep, f);
            }
            walk_expr(&l.seq, f);
            for s in &l.stages {
                if let Some(b) = &s.body {
                    walk_expr(b, f);
                }
            }
            if let Some(b) = &l.body {
                walk_expr(b, f);
            }
        }
        ExprKind::Match(m) => walk_match(m, f),
        ExprKind::Block(b, tail) => {
            walk_block(b, f);
            if let Some(t) = tail {
                walk_expr(t, f);
            }
        }
        ExprKind::StructLit(_, items, _) | ExprKind::Variant(_, _, items, _) | ExprKind::Tuple(items) | ExprKind::Array(items) | ExprKind::ListLit(items) => {
            for i in items {
                walk_expr(i, f);
            }
        }
        _ => {}
    }
    f(e);
}
