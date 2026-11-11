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
    Match(Box<Match>),
    Return(Option<Expr>),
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
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pats: Vec<Pat>,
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
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Ty,
    pub span: Span,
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
    /// `Box<T>` to `T`
    BoxDeref,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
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
    MathExp,
    MathLn,
    MathMin,
    MathMax,
    OsArgs,
    BoxNew,
    ListNew,
    ListWithCapacity,
    ListFilled,
    ListPush,
    ListPop,
    ListClear,
    ListContains,
    ListReverse,
    ListSwap,
    ListInsert,
    ListRemove,
    ListSort,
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
    StrTrim,
    StrToUpper,
    StrToLower,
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
    Call(FnId, Vec<Arg>),
    Builtin(Builtin, Vec<Arg>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>),
    Coerce(Coerce, Box<Expr>),
    /// Takes the value out of an owning place; the place becomes unusable.
    Move(Box<Expr>),
    /// `x?`: the success value, or an early return.
    Try(Box<Expr>),
    /// `x!`
    Unwrap(Box<Expr>),
    /// `a ?? b`; the bool is true when the result is a view into `a` or `b`.
    Coalesce(Box<Expr>, Box<Expr>, bool),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Match(Box<Match>),
    /// Statements followed by an optional value.
    Block(Box<Block>, Option<Box<Expr>>),
    StructLit(usize, Vec<Expr>),
    Variant(usize, usize, Vec<Expr>),
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    ListLit(Vec<Expr>),
    NoneLit,
    ErrorNew(Box<Expr>),
    Range(Box<Expr>, Box<Expr>),
    /// Code generation only: a value already evaluated into a C temporary (a pointer when the bool is set).
    Hoisted(String, bool),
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
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<VariantDef>,
}

impl EnumDef {
    pub fn is_plain(&self) -> bool {
        self.variants.iter().all(|v| v.fields.is_empty())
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
}

#[derive(Clone, Debug)]
pub struct Program {
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    pub fns: Vec<Function>,
    pub tests: Vec<FnId>,
    pub main: Option<FnId>,
}

impl crate::types::TypeNames for Program {
    fn struct_name(&self, id: usize) -> &str {
        &self.structs[id].name
    }
    fn enum_name(&self, id: usize) -> &str {
        &self.enums[id].name
    }
}
