//! The syntax tree produced by the parser.

use crate::lexer::FmtSpec;
use crate::source::Span;

#[derive(Clone, Debug)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

/// `@name` or `@name(arguments)` before a declaration, a field, a variant or a test.
#[derive(Clone, Debug)]
pub struct Attr {
    pub name: String,
    /// From `@` to the end of the attribute.
    pub span: Span,
    /// The text between the parentheses, as in `@timeout(10)`.
    pub arg: Option<String>,
    /// The arguments, when they are numbers and strings, each optionally named:
    /// `@deprecated("use `fetch`", replace: "fetch")`. None when the parentheses hold
    /// anything else.
    pub args: Option<Vec<AttrArg>>,
}

#[derive(Clone, Debug)]
pub struct AttrArg {
    /// `replace:` in `replace: "fetch"`.
    pub name: Option<Ident>,
    pub value: AttrValue,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttrValue {
    Number(String),
    /// A string literal; `false` when it held an interpolation, which an attribute cannot.
    Str(String, bool),
}

impl Attr {
    /// The positional string argument at `index`, as in the message of `@deprecated("...")`.
    pub fn str_arg(&self, index: usize) -> Option<&str> {
        let args = self.args.as_ref()?;
        match &args.iter().filter(|a| a.name.is_none()).nth(index)?.value {
            AttrValue::Str(s, true) => Some(s),
            _ => None,
        }
    }
    /// The string argument named `name`, as `replace` in `replace: "fetch"`.
    pub fn named_str(&self, name: &str) -> Option<(&str, Span)> {
        let a = self.args.as_ref()?.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == name))?;
        match &a.value {
            AttrValue::Str(s, true) => Some((s, a.span)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum TypeExpr {
    Named { name: Ident, args: Vec<TypeExpr>, span: Span },
    Slice(Box<TypeExpr>, Span),
    Array(Box<TypeExpr>, Box<Expr>, Span),
    Tuple(Vec<TypeExpr>, Span),
    Optional(Box<TypeExpr>, Span),
    Void(Span),
    /// `any Interface`
    Any(Ident, Span),
    /// `fn(A, B): R`, with the mode written before each parameter: `fn(mut S, own T)`
    Fn(Vec<TypeExpr>, Option<Box<TypeExpr>>, Span, Vec<ParamMode>),
    /// `extern fn(A, B): R`, a C function pointer
    CFn(Vec<TypeExpr>, Option<Box<TypeExpr>>, Span),
    /// `shared T`, `shared mut T`, `weak T`, `weak mut T`
    Handle { weak: bool, mutable: bool, inner: Box<TypeExpr>, span: Span },
    /// `*T`, a raw pointer
    Ptr(Box<TypeExpr>, Span),
    /// `c.sqlite3`: a type from an imported C header
    Qualified(Ident, Ident, Vec<TypeExpr>, Span),
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Named { span, .. }
            | TypeExpr::Slice(_, span)
            | TypeExpr::Array(_, _, span)
            | TypeExpr::Tuple(_, span)
            | TypeExpr::Optional(_, span)
            | TypeExpr::Void(span)
            | TypeExpr::Any(_, span)
            | TypeExpr::Fn(_, _, span, _)
            | TypeExpr::CFn(_, _, span)
            | TypeExpr::Handle { span, .. }
            | TypeExpr::Ptr(_, span)
            | TypeExpr::Qualified(_, _, _, span)
 => *span,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    pub items: Vec<Item>,
    /// Whether each item is marked `pub`, so other modules can use it.
    pub public: Vec<bool>,
    /// The module's own documentation: the `//!` lines at the top of the file.
    pub doc: Option<Doc>,
}

/// A documentation comment: the `///` lines right above a declaration, or the `//!` lines at
/// the top of a file, as text without the markers.
#[derive(Clone, Debug)]
pub struct Doc {
    pub text: String,
    /// From the first marker to the end of the last line.
    pub span: Span,
}

impl Item {
    /// The documentation comment of a declaration.
    pub fn doc(&self) -> Option<&Doc> {
        match self {
            Item::Fn(f) => f.doc.as_ref(),
            Item::Struct(s) => s.doc.as_ref(),
            Item::Enum(e) => e.doc.as_ref(),
            Item::Const(c) => c.doc.as_ref(),
            Item::Interface(i) => i.doc.as_ref(),
            Item::Alias(a) => a.doc.as_ref(),
            Item::Test(_) | Item::Import(_) => None,
        }
    }

    /// The attributes written before a declaration.
    pub fn attrs(&self) -> &[Attr] {
        match self {
            Item::Fn(f) => &f.attrs,
            Item::Struct(s) => &s.attrs,
            Item::Enum(e) => &e.attrs,
            Item::Const(c) => &c.attrs,
            Item::Interface(i) => &i.attrs,
            Item::Alias(a) => &a.attrs,
            Item::Test(t) => &t.attrs,
            Item::Import(i) => &i.attrs,
        }
    }

    pub fn set_doc(&mut self, doc: Option<Doc>) {
        match self {
            Item::Fn(f) => f.doc = doc,
            Item::Struct(s) => s.doc = doc,
            Item::Enum(e) => e.doc = doc,
            Item::Const(c) => c.doc = doc,
            Item::Interface(i) => i.doc = doc,
            Item::Alias(a) => a.doc = doc,
            Item::Test(_) | Item::Import(_) => {}
        }
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Const(ConstDecl),
    Test(TestDecl),
    Import(ImportDecl),
    Interface(InterfaceDecl),
    /// `type Name<T> = Type`
    Alias(AliasDecl),
}

#[derive(Clone, Debug)]
pub struct AliasDecl {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub generics: Vec<Generic>,
    pub ty: TypeExpr,
    pub doc: Option<Doc>,
}

/// A type parameter with its bounds: `T: Shape + Ord`.
#[derive(Clone, Debug)]
pub struct Generic {
    pub name: Ident,
    pub bounds: Vec<TypeExpr>,
}

#[derive(Clone, Debug)]
pub struct InterfaceDecl {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub generics: Vec<Generic>,
    /// Signatures only; their bodies are empty.
    pub methods: Vec<FnDecl>,
    pub doc: Option<Doc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    Read,
    Mut,
    Own,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub mode: ParamMode,
    pub name: Ident,
    pub ty: Option<TypeExpr>,
    pub default: Option<Expr>,
    /// From the mode keyword (if any) to the end of the name.
    pub span: Span,
    pub is_self: bool,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: Ident,
    pub attrs: Vec<Attr>,
    pub generics: Vec<Generic>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub ret_ref: Option<Span>,
    /// `&mut T` returns.
    pub ret_mut: bool,
    pub body: Block,
    pub is_unsafe: bool,
    pub is_async: bool,
    /// `extern fn`: a C function declared by hand, with no body.
    pub is_extern: bool,
    /// A method or static function marked `pub`, which other modules may use.
    pub public: bool,
    pub span: Span,
    pub doc: Option<Doc>,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: Ident,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
    /// A struct field marked `pub`, which other modules may use.
    pub public: bool,
    pub doc: Option<Doc>,
    /// `@deprecated(...)`, `@experimental`.
    pub attrs: Vec<Attr>,
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub generics: Vec<Generic>,
    pub implements: Vec<TypeExpr>,
    pub fields: Vec<Field>,
    pub methods: Vec<FnDecl>,
    pub doc: Option<Doc>,
    /// `extern struct`: laid out as C lays out the same fields, so C can take it by value.
    pub is_extern: bool,
    /// `extern objc class` or `objc class`: an Objective-C class (`objc.rs`).
    pub objc: Option<ObjcClass>,
}

/// What `extern objc class Name: Super { ... }` and `objc class Name: Super, Protocol { ... }`
/// say beyond a struct's members.
#[derive(Clone, Debug)]
pub struct ObjcClass {
    /// The superclass, then the protocols, as written after the colon.
    pub supers: Vec<TypeExpr>,
    /// `extern objc class`: a class the runtime already has, whose methods are declared
    /// without bodies; otherwise a class the program defines, with fields and methods.
    pub is_extern: bool,
    /// From `extern` or `objc` to the class's name.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub fields: Vec<Field>,
    pub doc: Option<Doc>,
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub generics: Vec<Generic>,
    pub implements: Vec<TypeExpr>,
    pub variants: Vec<Variant>,
    pub methods: Vec<FnDecl>,
    pub doc: Option<Doc>,
}

#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub attrs: Vec<Attr>,
    pub name: Ident,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
    pub doc: Option<Doc>,
}

#[derive(Clone, Debug)]
pub struct TestDecl {
    pub name: String,
    pub span: Span,
    pub body: Block,
    /// `@serial`, `@timeout_...`: how `uni test` runs it.
    pub attrs: Vec<Attr>,
}

#[derive(Clone, Debug)]
pub struct ImportDecl {
    /// `@experimental import mongodb`: this file accepts the module's experimental items.
    pub attrs: Vec<Attr>,
    pub path: Vec<Ident>,
    pub alias: Option<Ident>,
    pub c_header: Option<String>,
    /// `link "m"`: a library the program is linked with.
    pub link: Option<String>,
    /// `import a.b.{x, y as z}`: names brought in directly, each with its new name.
    pub names: Option<Vec<(Ident, Option<Ident>)>>,
    /// `import pkg json.parser`: a file of the dependency named first.
    pub package: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Binding {
    Name(Ident),
    Discard(Span),
    Tuple(Vec<Binding>, Span),
}

impl Binding {
    pub fn span(&self) -> Span {
        match self {
            Binding::Name(i) => i.span,
            Binding::Discard(s) | Binding::Tuple(_, s) => *s,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let { kw: Span, is_var: bool, binding: Binding, ty: Option<TypeExpr>, value: Expr },
    /// `mut name = place`: a name for a place, through which it is changed in place.
    MutLet { kw: Span, name: Ident, ty: Option<TypeExpr>, value: Expr },
    Assign { target: Expr, op: Option<BinOp>, op_span: Span, value: Expr },
    Expr(Expr),
    While { cond: Expr, body: Block },
    For { is_mut: bool, first: Binding, second: Option<Binding>, iter: Expr, body: Block, span: Span },
    Return { value: Option<Expr>, span: Span },
    Break(Span),
    Continue(Span),
    Assert { cond: Expr, span: Span },
    /// `defer expr`: runs when the enclosing block exits.
    Defer { expr: Expr, span: Span },
    /// `unsafe { ... }`
    Unsafe { body: Block },
    /// `select { arm... }`: waits for whichever of several operations finishes first.
    Select { arms: Vec<SelectArm>, span: Span },
}

/// An arm of `select`: what it waits for, the name its value gets, and what runs when it is
/// the one that finishes first.
#[derive(Clone, Debug)]
pub struct SelectArm {
    /// `const binding =` (with the span of `const`), or `_ =` as `Binding::Discard`.
    pub binding: Option<(Span, Binding)>,
    /// `await task` in async code; `ch.receive_blocking()` or `time.sleep_blocking(ms)` elsewhere.
    pub wait: Expr,
    pub body: ArmBody,
}

#[derive(Clone, Debug)]
pub enum Cond {
    Expr(Expr),
    Let { binding: Binding, value: Expr, kw: Span },
}

#[derive(Clone, Debug)]
pub struct IfExpr {
    pub cond: Cond,
    pub then: Block,
    pub else_: Option<Else>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Else {
    Block(Block),
    If(Box<IfExpr>),
}

#[derive(Clone, Debug)]
pub struct MatchExpr {
    pub scrutinee: Expr,
    pub arms: Vec<Arm>,
    /// From `match` to the end of the scrutinee.
    pub head: Span,
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pats: Vec<Pattern>,
    /// `if cond` after the patterns: the arm runs only when it holds.
    pub guard: Option<Expr>,
    pub body: ArmBody,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ArmBody {
    Expr(Expr),
    Block(Block),
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Wild(Span),
    Bind(Ident),
    /// `mut name`: a binding that changes the matched value in place.
    MutBind(Ident),
    Int { text: String, neg: bool, span: Span },
    Str(String, Span),
    Char(u32, Span),
    Bool(bool, Span),
    Variant { name: Ident, args: Option<Vec<Pattern>>, span: Span },
    Tuple(Vec<Pattern>, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wild(s) | Pattern::Str(_, s) | Pattern::Char(_, s) | Pattern::Bool(_, s) | Pattern::Tuple(_, s) => *s,
            Pattern::Bind(i) | Pattern::MutBind(i) => i.span,
            Pattern::Int { span, .. } | Pattern::Variant { span, .. } => *span,
        }
    }
}

#[derive(Clone, Debug)]
pub enum StrPart {
    Lit(String),
    Expr(Expr, Option<FmtSpec>),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<Ident>,
    pub mut_span: Option<Span>,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    AddWrap,
    SubWrap,
    MulWrap,
    Shl,
    Shr,
    BitAnd,
    BitOr,
    BitXor,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Coalesce,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::AddWrap => "+%",
            BinOp::SubWrap => "-%",
            BinOp::MulWrap => "*%",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
            BinOp::Coalesce => "??",
        }
    }
    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// A value the checker has already evaluated; never written in source.
    Placeholder,
    Int(String),
    Float(String),
    Str(Vec<StrPart>),
    Char(u32),
    Bool(bool),
    Name(Ident),
    /// `List<i64>` in expression position, as in `List<i64>.new()`.
    TypePath { name: Ident, args: Vec<TypeExpr> },
    Field(Box<Expr>, Ident),
    TupleField(Box<Expr>, u32, Span),
    Index(Box<Expr>, Box<Expr>),
    Call { callee: Box<Expr>, args: Vec<Arg> },
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    As(Box<Expr>, TypeExpr),
    Range { lo: Box<Expr>, hi: Box<Expr>, inclusive: bool },
    Try(Box<Expr>),
    Unwrap(Box<Expr>),
    If(Box<IfExpr>),
    Match(Box<MatchExpr>),
    StructLit { ty: Box<Expr>, fields: Vec<(Ident, Expr)> },
    /// `Map<K, V> { key: value }` or `Set<T> { item }`; each entry has a value only in a map.
    CollectionLit { ty: Box<Expr>, entries: Vec<(Expr, Option<Expr>)> },
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    Paren(Box<Expr>),
    /// `(x, mut y: i64) => body`; `trailing` for a block written after a call's arguments.
    Closure { params: Vec<ClosureParam>, body: Box<ClosureBody>, trailing: bool },
    /// `async (a) => body`: a closure whose body may `await`; calling it starts a task.
    AsyncClosure(Box<Expr>),
    /// `shared value`, `shared mut value`, or `weak handle`.
    Handle { weak: bool, mutable: bool, value: Box<Expr> },
    /// `await task`
    Await(Box<Expr>),
    /// `&x`: the address of a place
    AddrOf(Box<Expr>),
    /// `p.*`
    Deref(Box<Expr>),
    /// `null`
    Null,
    /// `c"text"`: a NUL-terminated C string, `*u8`
    CStr(String),
    /// `value.method<T>`, called with explicit type arguments
    GenericField(Box<Expr>, Ident, Vec<TypeExpr>),
    /// `return`, `break` or `continue` on the right of `??`: leaves instead of giving a value.
    Jump(Box<Stmt>),
}

/// A closure's parameter: `x`, `x: i64`, `mut s` or `own x: String`.
#[derive(Clone, Debug)]
pub struct ClosureParam {
    pub mode: ParamMode,
    /// The `mut` or `own` keyword, when one is written.
    pub mode_span: Option<Span>,
    pub name: Ident,
    pub ty: Option<TypeExpr>,
}

#[derive(Clone, Debug)]
pub enum ClosureBody {
    Expr(Expr),
    Block(Block),
}
