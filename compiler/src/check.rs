//! Name resolution, type checking and lowering to the typed IR.

use std::collections::{HashMap, HashSet};

use crate::ast::{self, BinOp, ParamMode, UnOp};
use crate::diag::{edit, edit_distance, Diagnostic};
use crate::exhaust;
use crate::ir::{self, Builtin, Coerce, ExprKind as K, LocalKind, ViewSource};
use crate::source::{Source, Span};
use crate::types::{fn_ty, mode_prefix, show, IntKind, Modes, Ty, TypeNames, I64};

mod components;
pub mod hot;
mod meant;
mod stability;

// ---------- tables ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Sym {
    Fn(usize),
    Struct(usize),
    Enum(usize),
    Const(usize),
    Variant(usize, usize),
    Field(usize, usize),
    Iface(usize),
    TParam(u32),
    /// `import a.b`: another file of the program.
    Module(usize),
    /// `type Name = ...`
    Alias(usize),
}

struct FieldInfo<'a> {
    name: String,
    span: Span,
    ty: Ty,
    ty_span: Span,
    default: Option<&'a ast::Expr>,
}

struct StructInfo<'a> {
    name: String,
    span: Span,
    fields: Vec<FieldInfo<'a>>,
    methods: HashMap<String, usize>,
    owned: bool,
    decl: &'a ast::StructDecl,
    /// Type parameters of a generic struct (the template).
    tparams: Vec<u32>,
    /// The template and type arguments; a template points at itself with its own parameters.
    template: Option<(usize, Vec<Ty>)>,
    implements: Vec<usize>,
    /// For instances: whether the fields have been filled in from the template.
    filled: bool,
}

struct VariantInfo<'a> {
    name: String,
    span: Span,
    fields: Vec<FieldInfo<'a>>,
}

struct EnumInfo<'a> {
    name: String,
    span: Span,
    variants: Vec<VariantInfo<'a>>,
    methods: HashMap<String, usize>,
    owned: bool,
    decl: &'a ast::EnumDecl,
    implements: Vec<usize>,
    /// As for structs: the type parameters of a generic enum, the template and type arguments of
    /// an instance, and whether an instance's variants have been filled in.
    tparams: Vec<u32>,
    template: Option<(usize, Vec<Ty>)>,
    filled: bool,
}

struct ParamInfo<'a> {
    name: String,
    mode: ParamMode,
    ty: Ty,
    span: Span,
    name_span: Span,
    default: Option<&'a ast::Expr>,
    is_self: bool,
    /// An async function's read-only parameter that the task keeps a copy of: callers pass
    /// `ty`, and the function sees `copied_ty`.
    copied: Option<Ty>,
}

struct FnInfo<'a> {
    name: String,
    span: Span,
    params: Vec<ParamInfo<'a>>,
    ret: Ty,
    ret_span: Option<Span>,
    owner: Option<Ty>,
    decl: Option<&'a ast::FnDecl>,
    body: Option<&'a ast::Block>,
    c_name: String,
    test_name: Option<String>,
    /// Type parameters: the owner struct's, then the function's own.
    tparams: Vec<u32>,
    ret_ref: bool,
    is_async: bool,
    /// Marked `@blocking`: it may wait on I/O.
    blocking: bool,
    /// `unsafe fn`: callable only from unsafe code.
    is_unsafe: bool,
    is_extern: bool,
    /// `@export`: the C symbol C calls it by.
    export: Option<String>,
    /// A method marked `pub`, or one that implements an interface: other modules may call it.
    public: bool,
}

/// Whether code may call `@blocking` functions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Blocking {
    /// In a `@blocking` function, a test, or a closure given to `spawn`.
    Allowed,
    /// The enclosing function must be marked `@blocking` first; the offset is where the fix goes.
    NeedsAttr(u32),
    /// In an async function, where waiting would stop every other task.
    Async,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bound {
    Iface(usize),
    Eq,
    Ord,
    Hash,
}

struct TParam<'a> {
    name: String,
    span: Span,
    bounds: Vec<Bound>,
    decl: &'a [ast::TypeExpr],
}

struct IfaceMethodInfo<'a> {
    name: String,
    span: Span,
    self_mode: ParamMode,
    params: Vec<(String, ParamMode, Ty)>,
    /// Each parameter's default value, written in the interface.
    defaults: Vec<Option<&'a ast::Expr>>,
    /// For an `async fn`, the copy of each read-only parameter that the task keeps, as for
    /// an async function.
    copied: Vec<Option<Ty>>,
    ret: Ty,
    is_async: bool,
    blocking: bool,
}

struct IfaceInfo<'a> {
    name: String,
    span: Span,
    decl: &'a ast::InterfaceDecl,
    methods: Vec<IfaceMethodInfo<'a>>,
}

struct ConstInfo<'a> {
    name: String,
    span: Span,
    decl: &'a ast::ConstDecl,
    state: u8, // 0 unchecked, 1 in progress, 2 done
    value: Option<ir::Expr>,
}

struct Ctx {
    locals: Vec<ir::Local>,
    scopes: Vec<Vec<usize>>,
    /// The locals in `scopes` by name, each with the depth of its scope: looking a name up
    /// through every scope made a function with many locals quadratic.
    by_name: HashMap<String, Vec<(usize, usize)>>,
    ret: Ty,
    ret_span: Option<Span>,
    fn_name: String,
    /// A `test` function, which always runs in a debug build: its `assert`s always run (W0005).
    in_test: bool,
    loops: u32,
    local_refs: Vec<Vec<Span>>,
    /// Locals a `defer` uses: they are used when the block ends, after any use written later.
    deferred: Vec<usize>,
    c_names: HashSet<String>,
    /// For each base of C names, the number to try next (`unique_c_name`).
    c_name_next: HashMap<String, u32>,
    /// For a closure: (local of the enclosing function, local here, held by pointer).
    captures: Vec<(usize, usize, bool)>,
    /// An owned closure copies what it captures; a borrowed one refers to it.
    closure_owned: bool,
    /// Why `return` is not allowed here, if it is not.
    no_return: Option<&'static str>,
    /// The return type is inferred from the first `return`.
    infer_ret: bool,
    /// Where a `?` made the inferred return type a `Result` or an optional before a `return`
    /// or the end of the body gave the whole type.
    try_span: Option<Span>,
    /// Type parameters in scope, for closures defined inside generic functions.
    tparams: Vec<u32>,
    /// Depth of closures passed to iterator methods, which are inlined.
    inline_closures: u32,
    /// How many loops enclose each local's declaration.
    local_loops: Vec<u32>,
    /// The patterns being checked match a temporary, whose parts the arms may take.
    taking: bool,
    /// Bindings of such patterns: views that may be moved out of.
    takeable: Vec<usize>,
    /// How many variants of types with `drop` the pattern being checked is inside, and the
    /// bindings made there, with that type: their values cannot be taken (E0310).
    in_drop: Vec<Ty>,
    drop_parts: Vec<(usize, Ty)>,
    is_async: bool,
    /// How many `await`s and `select`s are written so far, and how many there were when each
    /// local that holds a task was declared: whether a task can have run before its block ends.
    awaits: u32,
    task_locals: Vec<(usize, u32)>,
    blocking: Blocking,
    /// Inside a closure given to `spawn`, or a closure written in one: code that runs on a
    /// worker thread, where no async task, timer or wait on a socket may start (E0704).
    on_worker: bool,
    /// Inside an `unsafe` block or an `unsafe fn`.
    unsafe_ok: bool,
    /// For the editor index: the body this context checks, and the locals whose types were
    /// worked out, not written.
    scope: Span,
    inferred: Vec<usize>,
    /// Views declared with `const` or `var` from a place that could be named with `mut`
    /// instead, with the keyword, for the fix that says so.
    place_views: Vec<(usize, Span)>,
    /// A closure's read-only parameters whose `fn` type says `mut`: changing one needs
    /// `mut` written before it, which the error's fix adds.
    mut_hints: Vec<usize>,
    /// For a closure that keeps what it captures: the captures that are a copy of a plain field
    /// of a variable around it (`item.id`), each with the local of the enclosing context it is
    /// read from and the struct fields on the way, by struct and index.
    path_caps: Vec<(usize, usize, Vec<(usize, usize)>)>,
    /// The children blocks being checked (SPEC.md section 8.2), innermost last.
    kids: Vec<Kids>,
    /// The statements being checked are those of the innermost children block, not of a block
    /// inside one of its expressions.
    kids_active: bool,
}

/// A children block being checked: the hidden list its elements are pushed onto, their type
/// once it is known, the loops around the block, and how many elements are written outside
/// loops, which the list is made with room for.
struct Kids {
    list: usize,
    elem: Option<Ty>,
    loops: u32,
    count: usize,
    /// The parameter the block fills, and where it is declared.
    param: String,
    param_span: Span,
}

/// The block written after a call's arguments, if `a` is one: the parser passes it as a closure
/// with no parameters, which a `List<T>` parameter takes as a children block instead.
fn kids_block(a: &ast::Arg) -> Option<&ast::Block> {
    match &a.value.kind {
        ast::ExprKind::Closure { params, body, trailing: true } if params.is_empty() => match &**body {
            ast::ClosureBody::Block(b) => Some(b),
            ast::ClosureBody::Expr(_) => None,
        },
        _ => None,
    }
}

impl Ctx {
    fn global() -> Ctx {
        Ctx {
            locals: vec![],
            scopes: vec![vec![]],
            by_name: HashMap::new(),
            ret: Ty::Void,
            ret_span: None,
            fn_name: String::new(),
            in_test: false,
            loops: 0,
            local_refs: vec![],
            deferred: vec![],
            c_names: HashSet::new(),
            c_name_next: HashMap::new(),
            captures: vec![],
            closure_owned: false,
            no_return: None,
            infer_ret: false,
            try_span: None,
            tparams: vec![],
            inline_closures: 0,
            local_loops: vec![],
            taking: false,
            takeable: vec![],
            in_drop: vec![],
            drop_parts: vec![],
            is_async: false,
            awaits: 0,
            task_locals: vec![],
            blocking: Blocking::Allowed,
            on_worker: false,
            unsafe_ok: false,
            scope: Span::default(),
            inferred: vec![],
            place_views: vec![],
            mut_hints: vec![],
            path_caps: vec![],
            kids: vec![],
            kids_active: false,
        }
    }
}

/// What kind of place an expression is, for deciding between moves and views.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cat {
    /// A fresh value; whoever receives it owns it.
    Owned,
    /// A location reached from a local.
    Place { root: usize, bare: bool, indexed: bool },
    /// Refers to data owned elsewhere.
    View,
}

pub struct Checker<'a> {
    src: &'a Source,
    diags: Vec<Diagnostic>,
    /// Warnings, kept apart from `diags` so that they never stop a program from building.
    warnings: Vec<Diagnostic>,
    /// The names W0005's fixes have given out in this file, so that two fixes never clash.
    /// The names W0005's fixes give, by the `assert` they are for: one checked again (a body
    /// checked twice, or an editor's second look) keeps its name.
    assert_names: Vec<(u32, String)>,
    /// Built-in names the program declares again (an error): what calls them means its own.
    taken_names: HashSet<String>,
    structs: Vec<StructInfo<'a>>,
    enums: Vec<EnumInfo<'a>>,
    fns: Vec<FnInfo<'a>>,
    consts: Vec<ConstInfo<'a>>,
    /// Filled for editors (`uni lsp`); `None` when only compiling.
    pub index: Option<std::rc::Rc<std::cell::RefCell<crate::index::Index>>>,
    /// Uses of declared names, resolved into the index once everything is declared.
    index_refs: Vec<(Sym, Span)>,
    /// What may follow a dot after a value of each type, as seen from each module: worked out
    /// once per type rather than at every dot.
    index_members: HashMap<(Ty, usize), std::sync::Arc<Vec<Member>>>,
    /// The same after a module or a type: (0 a module, 1 a built-in module, 2 an enum, 3 a
    /// struct; which one; the module looking).
    index_static_members: HashMap<(u8, usize, usize), std::sync::Arc<Vec<Member>>>,
    /// Calls of interface methods through a type parameter or `any`: (interface, method, name).
    index_iface_refs: Vec<(usize, usize, Span)>,
    /// Uses of built-in functions, types, methods and modules, by their key in `builtin_doc`.
    index_builtin_refs: Vec<(String, Span)>,
    globals: HashMap<String, Sym>,
    modules: HashMap<String, Span>,
    /// The files this file imports as modules, by the name used here. A function may share
    /// the name: `json.parse(text)` is the module, `json(value)` the function.
    imports: HashMap<String, usize>,
    /// Multi-file programs: the module being checked, the scopes of the others (swapped in
    /// with `enter`), each module's own items with whether they are `pub`, module names,
    /// and the module each file holds.
    cur_module: usize,
    saved_scopes: Vec<Scope>,
    own_items: Vec<HashMap<String, (Sym, bool, Span)>>,
    module_names: Vec<String>,
    module_prefixes: Vec<String>,
    module_links: Vec<HashMap<u32, usize>>,
    /// The root of each module's package, where its `assets` folder is.
    module_roots: Vec<std::path::PathBuf>,
    file_module: Vec<usize>,
    refs: HashMap<Sym, Vec<Span>>,
    out: Vec<Option<ir::Function>>,
    cur: Ctx,
    /// Type parameters visible while resolving types, by name.
    generic_scope: HashMap<String, u32>,
    tparams: Vec<TParam<'a>>,
    ifaces: Vec<IfaceInfo<'a>>,
    instances: HashMap<(usize, Vec<Ty>), usize>,
    fields_resolved: bool,
    /// The function being checked returns `&T`.
    cur_ret_ref: bool,
    /// Enclosing functions while a closure body is checked, innermost last.
    outer: Vec<Ctx>,
    /// The closure literal about to be checked is passed to a read-only parameter.
    borrow_closure: bool,
    /// The closure literal about to be checked is given to `spawn`.
    spawn_closure: bool,
    /// Checking the operand of a misplaced `await`, already reported.
    bad_await: bool,
    /// Whether the item being collected is `pub`.
    next_public: bool,
    enum_instances: HashMap<(usize, Vec<Ty>), usize>,
    visiting: std::cell::RefCell<HashSet<(u8, usize)>>,
    /// What the next `ExprKind::Placeholder` stands for.
    placeholder: Option<ir::Expr>,
    /// `type` aliases, and whether each is being resolved (to catch one that refers to itself).
    aliases: Vec<(&'a ast::AliasDecl, bool)>,
    /// While an alias is resolved: what its type parameters stand for.
    alias_args: HashMap<String, Ty>,
    /// Types that implement `Display`: (is a struct, id).
    display_types: HashSet<(bool, usize)>,
    /// The static `from` functions of each type, which may be several: (is a struct, id of
    /// the template).
    froms: HashMap<(bool, usize), Vec<usize>>,
    /// `import c`: headers, libraries, the names the C namespaces go by, and what the
    /// headers declare, read when first needed.
    c_headers: Vec<String>,
    c_links: Vec<String>,
    c_aliases: HashMap<String, Span>,
    c_items: Option<crate::cimport::Probed>,
    uses_async: bool,
    /// The tests marked `@skip_waits`.
    skip_waits: Vec<ir::FnId>,
    /// A generic method that implements an interface's method: its own type arguments that
    /// make it match, as `transaction<void>` for `sql.Database.transaction`.
    method_targs: HashMap<usize, Vec<Ty>>,
    closure_count: usize,
    /// The function being checked and how many closures it has had so far: a closure is
    /// named after both, so its name stays the same when other functions change.
    closure_home: (String, usize),
    /// Each module's edition and features, from its package's `uni.toml`.
    module_settings: Vec<crate::pkg::Settings>,
    /// (module, module it imports as `@experimental import`): the first accepts the second's
    /// experimental items.
    experimental_imports: HashSet<(usize, usize)>,
    /// The files of methods written for component types (`components.rs`).
    generated_files: Vec<usize>,
    /// The modules whose tests are checked besides the entry file's.
    tests_of: Vec<usize>,
    /// `ui.Component`, once the standard library's `ui` is loaded: the interface, and the module.
    ui_component: Option<(usize, usize)>,
    /// Component types placed by a component call somewhere in the program (F5): their plain
    /// fields are props, set by the parent.
    placed: HashSet<usize>,
    /// Changes to a component's plain fields through a `mut` parameter: (where, struct, field).
    /// Each is E0409 if the component is placed by a parent.
    prop_writes: Vec<(Span, usize, usize)>,
    /// The function whose body is being checked, or `usize::MAX`; and, for `uni dev`
    /// (`check/hot.rs`), what each body did that the whole program is checked for after: the
    /// components it placed, the props it changed and the warnings it gave, by function.
    cur_fid: usize,
    placed_by: Vec<(usize, usize)>,
    prop_writes_by: Vec<(usize, Span, usize, usize)>,
    warning_fids: Vec<usize>,
}

impl<'a> TypeNames for Checker<'a> {
    fn struct_name(&self, id: usize) -> &str {
        &self.structs[id].name
    }
    fn enum_name(&self, id: usize) -> &str {
        &self.enums[id].name
    }
    fn param_name(&self, id: u32) -> &str {
        &self.tparams[id as usize].name
    }
    fn iface_name(&self, id: usize) -> &str {
        &self.ifaces[id].name
    }
}

const PRELUDE: &[&str] = &[
    "print", "eprint", "error", "panic", "Some", "None", "Ok", "Err", "String", "List", "Map", "Set", "Box", "Result", "Error",
    "ref_count", "same", "size_of", "spawn", "Task", "Mutex", "Channel", "alloc", "free", "Arena",
];

const BUILTIN_TYPES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str"];

// ---------- naming ----------

fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words = vec![];
    let mut cur = String::new();
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '_' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if c.is_uppercase() && !cur.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).map(|n| n.is_lowercase()).unwrap_or(false);
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                words.push(std::mem::take(&mut cur));
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn to_snake(name: &str) -> String {
    words(name).iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("_")
}

fn to_pascal(name: &str) -> String {
    words(name)
        .iter()
        .map(|w| {
            let lower = w.to_lowercase();
            let mut c = lower.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn to_upper_snake(name: &str) -> String {
    words(name).iter().map(|w| w.to_uppercase()).collect::<Vec<_>>().join("_")
}

fn is_snake(name: &str) -> bool {
    name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
fn is_pascal(name: &str) -> bool {
    name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) && !name.contains('_')
}
fn is_upper_snake(name: &str) -> bool {
    name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn article(t: &str) -> &'static str {
    let t = t.trim_start_matches('`');
    match t.chars().next() {
        Some('i') | Some('f') | Some('a') | Some('e') | Some('o') | Some('E') | Some('A') | Some('I') | Some('O') => "an",
        _ => "a",
    }
}

fn parse_int_literal(text: &str) -> Option<u128> {
    let t: String = text.chars().filter(|c| *c != '_').collect();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u128::from_str_radix(h, 16).ok()
    } else if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        u128::from_str_radix(b, 2).ok()
    } else if let Some(o) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        u128::from_str_radix(o, 8).ok()
    } else {
        t.parse().ok()
    }
}

/// A mutex locked twice in one statement: the first `lock()` holds it until the statement
/// ends, so the second would wait for it forever (E0158). The head of an `if`, loop or `match`,
/// a statement or a value, and of a guard gives its locks back once it has its value, before
/// what follows runs; the branches of an `if` or `match` value never both run.
fn double_locks(stmts: &[ir::Stmt], src: &crate::source::Source) -> Vec<Diagnostic> {
    fn key(e: &ir::Expr) -> Option<String> {
        match &e.kind {
            K::Local(id) => Some(id.to_string()),
            K::Field(b, i) => Some(format!("{}.{}", key(b)?, i)),
            K::TupleField(b, i) => Some(format!("{}.t{}", key(b)?, i)),
            K::Coerce(Coerce::BoxDeref | Coerce::SharedDeref, b) => key(b),
            _ => None,
        }
    }
    struct Walk<'s> {
        src: &'s crate::source::Source,
        out: Vec<Diagnostic>,
    }
    impl Walk<'_> {
        /// The head of an `if` or `match`, or a guard, run while the statement holds `held`.
        fn head(&mut self, e: &ir::Expr, held: &[(String, Span)]) {
            self.expr(e, &mut held.to_vec());
        }

        /// `held` is what the statement has locked before `e` runs.
        fn expr(&mut self, e: &ir::Expr, held: &mut Vec<(String, Span)>) {
            match &e.kind {
                K::Builtin(b, args) if b.is_lock() => {
                    self.expr(&args[0].expr, held);
                    let Some(k) = key(&args[0].expr) else { return };
                    if let Some((_, first)) = held.iter().find(|(h, _)| *h == k) {
                        let name = self.src.slice(args[0].expr.span).to_string();
                        if !self.out.iter().any(|d| d.span == e.span) {
                            self.out.push(
                                Diagnostic::new("E0158", format!("`{}` is locked twice in one statement", name), e.span, "locked again here, so this would wait for the lock to its left")
                                    .related(*first, "locked here, and held until the statement ends"),
                            );
                        }
                    } else {
                        held.push((k, e.span));
                    }
                }
                K::If(c, a, b) => {
                    self.head(c, held);
                    let mut h2 = held.clone();
                    self.expr(a, held);
                    self.expr(b, &mut h2);
                    for x in h2 {
                        if !held.iter().any(|(h, _)| *h == x.0) {
                            held.push(x);
                        }
                    }
                }
                // The rest of a chain runs with what its start locked still held, and gives the
                // locks back with its value, unless that is a view.
                K::Match(m) if m.chain => {
                    let mut within = held.clone();
                    self.expr(&m.scrut, &mut within);
                    for arm in &m.arms {
                        if let ir::ArmBody::Expr(x) = &arm.body {
                            self.expr(x, &mut within.clone());
                        }
                    }
                    if is_view_type(&m.ty) {
                        *held = within;
                    }
                }
                K::Match(m) => {
                    self.head(&m.scrut, held);
                    let before = held.clone();
                    for arm in &m.arms {
                        let mut h2 = before.clone();
                        if let Some(g) = &arm.guard {
                            self.head(g, &h2);
                        }
                        if let ir::ArmBody::Expr(x) = &arm.body {
                            self.expr(x, &mut h2);
                        }
                        for x in h2 {
                            if !held.iter().any(|(h, _)| *h == x.0) {
                                held.push(x);
                            }
                        }
                    }
                }
                // Statements in a value are statements of their own; only the value counts.
                K::Block(_, tail) => {
                    if let Some(t) = tail {
                        self.expr(t, held);
                    }
                }
                // Each element of a chain is a statement of its own (`codegen.rs`), but what
                // the statement holds is still held.
                K::Iter(l) => {
                    self.expr(&l.seq, held);
                    if let ir::IterSource::Split(sep) = &l.source {
                        self.expr(sep, held);
                    }
                    for n in l.counts() {
                        self.expr(n, held);
                    }
                    let mut h2 = held.clone();
                    for st in l.stages.iter().filter(|s| !s.kind.counts()) {
                        if let Some(b) = &st.body {
                            self.expr(b, &mut h2);
                        }
                    }
                    if let Some(b) = &l.body {
                        self.expr(b, &mut h2);
                    }
                }
                _ => {
                    for k in ir::children(e) {
                        self.expr(k, held);
                    }
                }
            }
        }
    }
    let mut w = Walk { src, out: vec![] };
    for s in stmts {
        let mut held = vec![];
        match s {
            ir::Stmt::Let { init: e, .. } | ir::Stmt::LetTuple { init: e, .. } | ir::Stmt::Discard(e) | ir::Stmt::Expr(e) | ir::Stmt::Assert(e, _) | ir::Stmt::Defer(e) => w.expr(e, &mut held),
            ir::Stmt::Return(Some(e)) => w.expr(e, &mut held),
            ir::Stmt::Assign { place, value, .. } => {
                w.expr(place, &mut held);
                w.expr(value, &mut held);
            }
            ir::Stmt::If { cond: ir::Cond::Bool(e), .. } | ir::Stmt::If { cond: ir::Cond::Some { opt: e, .. }, .. } | ir::Stmt::While { cond: e, .. } => w.expr(e, &mut held),
            ir::Stmt::ForEach { seq, .. } | ir::Stmt::ForSource { seq, .. } => w.expr(seq, &mut held),
            ir::Stmt::ForRange { lo, hi, .. } => {
                w.expr(lo, &mut held);
                w.expr(hi, &mut held);
            }
            ir::Stmt::Match(m) => w.expr(&m.scrut, &mut held),
            _ => {}
        }
    }
    w.out
}

/// A number on its own, which an interpolation would only copy into the text: `{4}`.
fn is_literal(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Int(_) | ast::ExprKind::Float(_) => true,
        ast::ExprKind::Unary(ast::UnOp::Neg, x) => matches!(x.kind, ast::ExprKind::Int(_) | ast::ExprKind::Float(_)),
        _ => false,
    }
}

/// A tuple or list written out, whose elements' types can come from what it is compared with.
fn is_compound_literal(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Tuple(_) | ast::ExprKind::List(_) => true,
        ast::ExprKind::Paren(x) => is_compound_literal(x),
        _ => false,
    }
}

fn is_untyped_literal(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Int(_) | ast::ExprKind::Float(_) | ast::ExprKind::Null => true,
        ast::ExprKind::Unary(UnOp::Neg | UnOp::BitNot, x) | ast::ExprKind::Paren(x) => is_untyped_literal(x),
        ast::ExprKind::Binary(op, l, r) => {
            matches!(
                op,
                BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Rem
                    | BinOp::AddWrap
                    | BinOp::SubWrap
                    | BinOp::MulWrap
                    | BinOp::BitAnd
                    | BinOp::BitOr
                    | BinOp::BitXor
                    | BinOp::Shl
                    | BinOp::Shr
            ) && is_untyped_literal(l)
                && is_untyped_literal(r)
        }
        // `if c { 1 } else { 2 }` and a `match` of numbers, which take their type from around them.
        ast::ExprKind::If(ifx) => untyped_if(ifx),
        ast::ExprKind::Match(m) => {
            !m.arms.is_empty()
                && m.arms.iter().all(|a| match &a.body {
                    ast::ArmBody::Expr(e) => is_untyped_literal(e),
                    ast::ArmBody::Block(b) => untyped_block(b),
                })
        }
        _ => false,
    }
}

fn untyped_if(ifx: &ast::IfExpr) -> bool {
    untyped_block(&ifx.then)
        && match &ifx.else_ {
            Some(ast::Else::Block(b)) => untyped_block(b),
            Some(ast::Else::If(i)) => untyped_if(i),
            None => false,
        }
}

fn untyped_block(b: &ast::Block) -> bool {
    matches!(b.stmts.as_slice(), [ast::Stmt::Expr(e)] if is_untyped_literal(e))
}

/// A number literal, which becomes one node of the typed program.
fn is_bare_number(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Int(_) | ast::ExprKind::Float(_) => true,
        ast::ExprKind::Unary(UnOp::Neg, x) => matches!(x.kind, ast::ExprKind::Int(_) | ast::ExprKind::Float(_)),
        ast::ExprKind::Paren(x) => is_bare_number(x),
        _ => false,
    }
}

/// A block whose value is a bare number: `{ 0 }`.
fn block_is_literal(b: &ast::Block) -> bool {
    matches!(b.stmts.as_slice(), [ast::Stmt::Expr(e)] if is_bare_number(e))
}

/// The value type inside `T?` and `Result<T>`, for typing literals.
fn literal_target(t: &Ty) -> &Ty {
    match t {
        Ty::Option(inner) => literal_target(inner),
        Ty::Result(v, _) => literal_target(v),
        _ => t,
    }
}

use crate::modules::STD_MODULES;

/// The names visible in one module: its items and what it imports.
#[derive(Default)]
struct Scope {
    globals: HashMap<String, Sym>,
    modules: HashMap<String, Span>,
    /// The files this file imports as modules, by the name used here. A function may share
    /// the name: `json.parse(text)` is the module, `json(value)` the function.
    imports: HashMap<String, usize>,
    c_aliases: HashMap<String, Span>,
}

/// Where an item's declaration starts, for the file it is in.
pub fn item_span(item: &ast::Item) -> Span {
    match item {
        ast::Item::Fn(f) => f.span,
        ast::Item::Struct(s) => s.name.span,
        ast::Item::Enum(e) => e.name.span,
        ast::Item::Const(c) => c.name.span,
        ast::Item::Test(t) => t.span,
        ast::Item::Import(i) => i.span,
        ast::Item::Interface(i) => i.name.span,
        ast::Item::Alias(a) => a.name.span,
    }
}

/// The functions of the `io`, `fs` and `os` modules, and of `sys` for the standard library's
/// Uni modules (among them `process` and `compress`): parameters, result, and
/// whether they may wait (`@blocking`).
fn std_fn(m: &str, name: &str) -> Option<(ir::StdFn, Vec<Ty>, Ty, bool)> {
    use ir::StdFn as F;
    let res = |t: Ty| Ty::Result(Box::new(t), Box::new(Ty::Error));
    let task = |t: Ty| Ty::Task(Box::new(t));
    let bytes = Ty::Slice(Box::new(Ty::Int(IntKind::U8)));
    let strs = Ty::Slice(Box::new(Ty::Str));
    Some(match (m, name) {
        ("io", "read_line") => (F::IoReadLine, vec![], Ty::Option(Box::new(Ty::String)), true),
        ("io", "read_all") => (F::IoReadAll, vec![], Ty::String, true),
        ("io", "write") => (F::IoWrite, vec![Ty::Str], Ty::Void, false),
        ("io", "ewrite") => (F::IoEwrite, vec![Ty::Str], Ty::Void, false),
        ("io", "flush") => (F::IoFlush, vec![], Ty::Void, false),
        ("fs", "read_text") => (F::FsReadText, vec![Ty::Str], res(Ty::String), true),
        ("fs", "read_bytes") => (F::FsReadBytes, vec![Ty::Str], res(Ty::List(Box::new(Ty::Int(IntKind::U8)))), true),
        ("fs", "write_text") => (F::FsWriteText, vec![Ty::Str, Ty::Str], res(Ty::Void), true),
        ("fs", "write_bytes") => (F::FsWriteBytes, vec![Ty::Str, bytes], res(Ty::Void), true),
        ("fs", "append_text") => (F::FsAppendText, vec![Ty::Str, Ty::Str], res(Ty::Void), true),
        ("fs", "exists") => (F::FsExists, vec![Ty::Str], Ty::Bool, true),
        ("fs", "is_dir") => (F::FsIsDir, vec![Ty::Str], Ty::Bool, true),
        ("fs", "list_dir") => (F::FsListDir, vec![Ty::Str], res(Ty::List(Box::new(Ty::String))), true),
        ("fs", "create_dir") => (F::FsCreateDir, vec![Ty::Str], res(Ty::Void), true),
        ("fs", "remove") => (F::FsRemove, vec![Ty::Str], res(Ty::Void), true),
        ("fs", "rename") => (F::FsRename, vec![Ty::Str, Ty::Str], res(Ty::Void), true),
        ("os", "env") => (F::OsEnv, vec![Ty::Str], Ty::Option(Box::new(Ty::String)), false),
        ("os", "exit") => (F::OsExit, vec![I64], Ty::Never, false),
        ("testing", "skip") => (F::TestingSkip, vec![Ty::Str], Ty::Never, false),
        ("os", "cwd") => (F::OsCwd, vec![], res(Ty::String), false),
        ("os", "home") => (F::OsHome, vec![], res(Ty::String), false),
        ("os", "caches") => (F::OsCaches, vec![], res(Ty::String), false),
        ("os", "documents") => (F::OsDocuments, vec![], res(Ty::String), false),
        ("os", "peak_memory") => (F::OsPeakMemory, vec![], I64, false),
        // Internal to the standard library's Uni modules.
        ("sys", "process_run") => (F::ProcessRun, vec![Ty::Str, strs.clone()], res(I64), true),
        ("sys", "process_output") => (F::ProcessOutput, vec![Ty::Str, strs.clone()], res(Ty::String), true),
        ("sys", "secure_random") => (F::SysSecureRandom, vec![I64], Ty::List(Box::new(Ty::Int(IntKind::U8))), false),
        ("sys", "random_u64") => (F::SysRandomU64, vec![], Ty::Int(IntKind::U64), false),
        ("sys", "unix_ms") => (F::SysUnixMs, vec![], I64, false),
        ("sys", "process_random") => (F::SysProcessRandom, vec![], Ty::Int(IntKind::U64), false),
        ("sys", "process_counter") => (F::SysProcessCounter, vec![], Ty::Int(IntKind::U64), false),
        ("sys", "os_type") => (F::SysOsType, vec![], Ty::Str, false),
        ("sys", "f64_bits") => (F::SysF64Bits, vec![Ty::F64], Ty::Int(IntKind::U64), false),
        ("sys", "f64_from_bits") => (F::SysF64FromBits, vec![Ty::Int(IntKind::U64)], Ty::F64, false),
        ("sys", "utc_offset_min") => (F::SysUtcOffset, vec![I64], I64, false),
        // Files held open (`file`) and signals (`signal`).
        ("sys", "file_open") => (F::SysFileOpen, vec![Ty::Str, I64, I64], res(I64), true),
        ("sys", "file_read") => (F::SysFileRead, vec![I64, I64], res(Ty::List(Box::new(Ty::Int(IntKind::U8)))), true),
        ("sys", "file_write") => (F::SysFileWrite, vec![I64, Ty::Str], res(Ty::Void), true),
        ("sys", "file_write_bytes") => (F::SysFileWriteBytes, vec![I64, bytes.clone()], res(Ty::Void), true),
        ("sys", "file_seek") => (F::SysFileSeek, vec![I64, I64, I64], res(I64), true),
        ("sys", "file_sync") => (F::SysFileSync, vec![I64], res(Ty::Void), true),
        ("sys", "file_truncate") => (F::SysFileTruncate, vec![I64, I64], res(Ty::Void), true),
        ("sys", "file_lock") => (F::SysFileLock, vec![I64, I64], res(Ty::Bool), true),
        ("sys", "file_stat") => (F::SysFileStat, vec![Ty::Str, I64, Ty::Bool], res(Ty::List(Box::new(I64))), true),
        ("sys", "file_chmod") => (F::SysFileChmod, vec![Ty::Str, I64], res(Ty::Void), true),
        ("sys", "file_symlink") => (F::SysFileSymlink, vec![Ty::Str, Ty::Str], res(Ty::Void), true),
        ("sys", "file_read_link") => (F::SysFileReadLink, vec![Ty::Str], res(Ty::String), true),
        ("sys", "file_real_path") => (F::SysFileRealPath, vec![Ty::Str], res(Ty::String), true),
        ("sys", "file_close") => (F::SysFileClose, vec![I64], res(Ty::Void), false),
        ("sys", "file_copy") => (F::SysFileCopy, vec![Ty::Str, Ty::Str], res(I64), true),
        ("sys", "file_remove_all") => (F::SysFileRemoveAll, vec![Ty::Str], res(Ty::Void), true),
        ("sys", "temp_make") => (F::SysTempMake, vec![Ty::Str, Ty::Bool], res(Ty::String), true),
        ("sys", "pid") => (F::SysPid, vec![], I64, false),
        ("sys", "signal_number") => (F::SysSignalNumber, vec![I64], I64, false),
        ("sys", "signal_listen") => (F::SysSignalListen, vec![], res(Ty::List(Box::new(I64))), false),
        ("sys", "signal_add") => (F::SysSignalAdd, vec![I64, I64], res(Ty::Void), false),
        ("sys", "signal_close") => (F::SysSignalClose, vec![I64, I64], Ty::Void, false),
        ("sys", "signal_poll") => (F::SysSignalPoll, vec![I64], I64, false),
        ("sys", "signal_set") => (F::SysSignalSet, vec![I64, I64], Ty::Void, false),
        ("sys", "signal_send") => (F::SysSignalSend, vec![I64, I64], res(Ty::Void), false),
        // Watching files (`watch`): a watcher is a handle; reads wait up to a time in milliseconds
        // (0 for none) and give the records found, an empty list when the time ran out.
        ("sys", "watch_backend") => (F::SysWatchBackend, vec![], Ty::Str, false),
        ("sys", "watch_open") => (F::SysWatchOpen, vec![Ty::Str, Ty::Bool], res(I64), true),
        ("sys", "watch_read") => (F::SysWatchRead, vec![I64, I64], res(Ty::List(Box::new(Ty::Int(IntKind::U8)))), true),
        ("sys", "watch_read_async") => (F::SysWatchReadAsync, vec![I64, I64], task(res(Ty::List(Box::new(Ty::Int(IntKind::U8))))), false),
        ("sys", "watch_close") => (F::SysWatchClose, vec![I64], Ty::Void, false),
        ("sys", "watch_free") => (F::SysWatchFree, vec![I64], Ty::Void, false),
        // The last `i64` of a network operation is its timeout in milliseconds; 0 for none.
        ("sys", "tcp_connect") => (F::SysTcpConnect, vec![Ty::Str, I64, I64], res(I64), true),
        ("sys", "tcp_listen") => (F::SysTcpListen, vec![Ty::Str, I64], res(I64), false),
        ("sys", "tcp_accept") => (F::SysTcpAccept, vec![I64, I64], res(I64), true),
        ("sys", "local_port") => (F::SysLocalPort, vec![I64], I64, false),
        // Connections are a socket and a TLS session (0 for none).
        ("sys", "read") => (F::SysRead, vec![I64, I64, I64, I64], res(Ty::List(Box::new(Ty::Int(IntKind::U8)))), true),
        ("sys", "write") => (F::SysWrite, vec![I64, I64, Ty::Str, I64], res(Ty::Void), true),
        ("sys", "write_bytes") => (F::SysWriteBytes, vec![I64, I64, bytes.clone(), I64], res(Ty::Void), true),
        ("sys", "close") => (F::SysClose, vec![I64, I64], Ty::Void, false),
        ("sys", "shutdown_write") => (F::SysShutdownWrite, vec![I64, I64], Ty::Void, false),
        ("sys", "idle") => (F::SysIdle, vec![I64], Ty::Bool, false),
        ("sys", "tls_fd") => (F::SysTlsFd, vec![I64, I64], I64, false),
        ("sys", "shutdown") => (F::SysShutdown, vec![I64, I64], Ty::Void, false),
        ("sys", "stop_listening") => (F::SysStopListening, vec![I64], Ty::Void, false),
        ("sys", "tls_connect") => (F::SysTlsConnect, vec![I64, Ty::Str, I64], res(I64), true),
        ("sys", "tls_connect_unverified") => (F::SysTlsConnectUnverified, vec![I64, Ty::Str, I64], res(I64), true),
        ("sys", "tls_server") => (F::SysTlsServer, vec![Ty::Str, Ty::Str], res(I64), false),
        ("sys", "tls_server_free") => (F::SysTlsServerFree, vec![I64], Ty::Void, false),
        // ALPN: a server context's protocols, as names separated by commas, and the one a
        // session agreed on ("" for none).
        ("sys", "tls_server_alpn") => (F::SysTlsServerAlpn, vec![I64, Ty::Str], res(Ty::Void), false),
        ("sys", "tls_alpn") => (F::SysTlsAlpn, vec![I64], Ty::String, false),
        ("sys", "tls_accept") => (F::SysTlsAccept, vec![I64, I64, I64], res(I64), true),
        // TLS with a chosen check of the server: 0 none, 1 its certificate, 2 the certificate and
        // the host name; then a PEM file of trusted certificates, "" for the system's, and the protocols
        // to offer with ALPN, separated by commas ("" for none).
        ("sys", "tls_connect_checked") => (F::SysTlsConnectChecked, vec![I64, Ty::Str, I64, I64, Ty::Str, Ty::Str], res(I64), true),
        // Tasks for async code.
        ("sys", "connect_async") => (F::SysConnectAsync, vec![Ty::Str, I64, I64], task(res(I64)), false),
        ("sys", "accept_async") => (F::SysAcceptAsync, vec![I64, I64], task(res(I64)), false),
        ("sys", "read_async") => (F::SysReadAsync, vec![I64, I64, I64, I64], task(res(Ty::List(Box::new(Ty::Int(IntKind::U8))))), false),
        ("sys", "write_async") => (F::SysWriteAsync, vec![I64, I64, Ty::Str, I64], task(res(Ty::Void)), false),
        ("sys", "write_bytes_async") => (F::SysWriteBytesAsync, vec![I64, I64, bytes.clone(), I64], task(res(Ty::Void)), false),
        // Text and then bytes, as one write: a response's head and its body.
        ("sys", "write_parts_async") => (F::SysWritePartsAsync, vec![I64, I64, Ty::Str, bytes.clone(), I64], task(res(Ty::Void)), false),
        ("sys", "tls_connect_async") => (F::SysTlsConnectAsync, vec![I64, Ty::Str, I64], task(res(I64)), false),
        ("sys", "tls_connect_unverified_async") => (F::SysTlsConnectUnverifiedAsync, vec![I64, Ty::Str, I64], task(res(I64)), false),
        ("sys", "tls_accept_async") => (F::SysTlsAcceptAsync, vec![I64, I64, I64], task(res(I64)), false),
        ("sys", "tls_connect_checked_async") => (F::SysTlsConnectCheckedAsync, vec![I64, Ty::Str, I64, I64, Ty::Str, Ty::Str], task(res(I64)), false),
        // SQLite: a connection, and the statements prepared on it.
        ("sys", "sqlite_open") => (F::SysSqliteOpen, vec![Ty::Str], res(I64), true),
        ("sys", "sqlite_close") => (F::SysSqliteClose, vec![I64], Ty::Void, false),
        ("sys", "sqlite_prepare") => (F::SysSqlitePrepare, vec![I64, Ty::Str, I64], res(I64), true),
        ("sys", "sqlite_tail") => (F::SysSqliteTail, vec![I64], I64, false),
        ("sys", "sqlite_param_count") => (F::SysSqliteParamCount, vec![I64], I64, false),
        ("sys", "sqlite_bind_null") => (F::SysSqliteBindNull, vec![I64, I64], res(Ty::Void), false),
        ("sys", "sqlite_bind_int") => (F::SysSqliteBindInt, vec![I64, I64, I64], res(Ty::Void), false),
        ("sys", "sqlite_bind_real") => (F::SysSqliteBindReal, vec![I64, I64, Ty::F64], res(Ty::Void), false),
        ("sys", "sqlite_bind_text") => (F::SysSqliteBindText, vec![I64, I64, Ty::Str], res(Ty::Void), false),
        ("sys", "sqlite_bind_blob") => (F::SysSqliteBindBlob, vec![I64, I64, bytes.clone()], res(Ty::Void), false),
        ("sys", "sqlite_step") => (F::SysSqliteStep, vec![I64], res(Ty::Bool), true),
        ("sys", "sqlite_column_count") => (F::SysSqliteColumnCount, vec![I64], I64, false),
        ("sys", "sqlite_column_name") => (F::SysSqliteColumnName, vec![I64, I64], Ty::String, false),
        ("sys", "sqlite_column_type") => (F::SysSqliteColumnType, vec![I64, I64], I64, false),
        ("sys", "sqlite_column_int") => (F::SysSqliteColumnInt, vec![I64, I64], I64, false),
        ("sys", "sqlite_column_real") => (F::SysSqliteColumnReal, vec![I64, I64], Ty::F64, false),
        ("sys", "sqlite_column_text") => (F::SysSqliteColumnText, vec![I64, I64], Ty::String, false),
        ("sys", "sqlite_column_blob") => (F::SysSqliteColumnBlob, vec![I64, I64], Ty::List(Box::new(Ty::Int(IntKind::U8))), false),
        ("sys", "sqlite_finalize") => (F::SysSqliteFinalize, vec![I64], Ty::Void, false),
        ("sys", "sqlite_changes") => (F::SysSqliteChanges, vec![I64], I64, false),
        ("sys", "sqlite_last_id") => (F::SysSqliteLastId, vec![I64], I64, false),
        // Child processes: program, arguments, folder, environment changes, whether to start
        // from an empty environment, how each of the three streams is connected, and the
        // process group (0 ours, 1 a new group, 2 a new session).
        ("sys", "proc_spawn") => (F::SysProcSpawn, vec![Ty::Str, strs.clone(), Ty::Str, strs, Ty::Bool, I64, I64, I64, I64], res(Ty::List(Box::new(I64))), false),
        ("sys", "proc_wait") => (F::SysProcWait, vec![I64], res(I64), true),
        ("sys", "proc_try_wait") => (F::SysProcTryWait, vec![I64], res(I64), false),
        ("sys", "proc_kill") => (F::SysProcKill, vec![I64, I64], res(Ty::Void), false),
        ("sys", "proc_kill_group") => (F::SysProcKillGroup, vec![I64, I64], res(Ty::Void), false),
        ("sys", "proc_group_alive") => (F::SysProcGroupAlive, vec![I64], Ty::Bool, false),
        ("sys", "proc_wait_async") => (F::SysProcWaitAsync, vec![I64], task(res(I64)), false),
        // The last `i64` is a time limit in milliseconds, 0 for none.
        ("sys", "proc_collect") => (F::SysProcCollect, vec![I64, bytes.clone(), I64, I64, I64, Ty::Bool], res(I64), true),
        // A child nobody will wait for: killed (its group with `true`) and waited for.
        ("sys", "proc_abandon") => (F::SysProcAbandon, vec![I64, Ty::Bool], Ty::Void, false),
        ("sys", "proc_forget") => (F::SysProcForget, vec![I64], Ty::Void, false),
        ("sys", "proc_take") => (F::SysProcTake, vec![I64, I64], Ty::List(Box::new(Ty::Int(IntKind::U8))), false),
        // Compression: whether to compress, the format (0 deflate, 1 zlib, 2 gzip, 3 either of
        // the last two) and the level.
        ("sys", "zlib_new") => (F::SysZlibNew, vec![Ty::Bool, I64, I64], res(I64), false),
        ("sys", "zlib_feed") => (F::SysZlibFeed, vec![I64, bytes, Ty::Bool], res(Ty::List(Box::new(Ty::Int(IntKind::U8)))), false),
        ("sys", "zlib_end") => (F::SysZlibEnd, vec![I64], Ty::Void, false),
        ("sys", "zlib_limit") => (F::SysZlibLimit, vec![I64, I64], Ty::Void, false),
        _ => return None,
    })
}

/// What a module offers, for the error when a name is not there.
fn std_names(m: &str) -> &'static str {
    match m {
        "io" => "`read_line`, `read_all`, `write`, `ewrite` and `flush`",
        "fs" => "`read_text`, `read_bytes`, `write_text`, `write_bytes`, `append_text`, `exists`, `is_dir`, `list_dir`, `create_dir`, `remove` and `rename`",
        "os" => "`args`, `env`, `exit`, `cwd`, `home`, `caches`, `documents`, `peak_memory` and `TARGET`",
        "testing" => "`skip`",
        _ => "",
    }
}

/// Whether the last step that changes a chain's values makes new ones, which are the chain's own.
fn makes_new(l: &ir::IterLoop) -> bool {
    let changes = |s: &&ir::Stage| matches!(s.kind, ir::StageKind::Map | ir::StageKind::Enumerate);
    l.stages.iter().rev().find(changes).map_or(false, |s| s.kind == ir::StageKind::Map)
}

/// Whether working `e` out calls anything, so that when it runs could be noticed.
fn runs_code(e: &ir::Expr) -> bool {
    let mut found = false;
    ir::walk_expr(e, &mut |x| {
        found |= !matches!(x.kind, K::Local(_) | K::Int(_) | K::StrLit(_) | K::StringLit(_) | K::Len(_) | K::Field(..) | K::TupleField(..) | K::Unary(..) | K::Binary(..) | K::Cast(_) | K::Coerce(..))
    });
    found
}

/// A number as it is written, with a minus sign and parentheses if it likes.
fn is_number_literal(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Int(_) | ast::ExprKind::Float(_) => true,
        ast::ExprKind::Unary(ast::UnOp::Neg, x) | ast::ExprKind::Paren(x) => is_number_literal(x),
        _ => false,
    }
}

pub fn is_view_type(t: &Ty) -> bool {
    match t {
        Ty::Str | Ty::Slice(_) => true,
        Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) => is_view_type(e),
        Ty::Result(a, b) | Ty::Map(a, b) => is_view_type(a) || is_view_type(b),
        Ty::Set(e) => is_view_type(e),
        Ty::Tuple(ts) => ts.iter().any(is_view_type),
        _ => false,
    }
}

impl<'a> Checker<'a> {
    pub fn new(src: &'a Source) -> Checker<'a> {
        Checker {
            index: None,
            index_refs: vec![],
            index_members: HashMap::new(),
            index_static_members: HashMap::new(),
            index_iface_refs: vec![],
            index_builtin_refs: vec![],
            taken_names: HashSet::new(),
            src,
            diags: vec![],
            warnings: vec![],
            assert_names: vec![],
            structs: vec![],
            enums: vec![],
            fns: vec![],
            consts: vec![],
            globals: HashMap::new(),
            modules: HashMap::new(),
            imports: HashMap::new(),
            cur_module: 0,
            saved_scopes: vec![],
            own_items: vec![HashMap::new()],
            module_names: vec![String::new()],
            module_prefixes: vec![String::new()],
            module_links: vec![HashMap::new()],
            module_roots: vec![std::path::PathBuf::new()],
            file_module: vec![0],
            refs: HashMap::new(),
            out: vec![],
            cur: Ctx::global(),
            generic_scope: HashMap::new(),
            tparams: vec![],
            ifaces: vec![],
            instances: HashMap::new(),
            fields_resolved: false,
            cur_ret_ref: false,
            outer: vec![],
            borrow_closure: false,
            spawn_closure: false,
            bad_await: false,
            next_public: false,
            enum_instances: HashMap::new(),
            visiting: std::cell::RefCell::new(HashSet::new()),
            placeholder: None,
            aliases: vec![],
            alias_args: HashMap::new(),
            display_types: HashSet::new(),
            froms: HashMap::new(),
            c_headers: vec![],
            c_links: vec![],
            c_aliases: HashMap::new(),
            c_items: None,
            uses_async: false,
            skip_waits: vec![],
            method_targs: HashMap::new(),
            closure_count: 0,
            closure_home: (String::from("top"), 0),
            module_settings: vec![],
            experimental_imports: HashSet::new(),
            generated_files: vec![],
            tests_of: vec![],
            ui_component: None,
            placed: HashSet::new(),
            prop_writes: vec![],
            cur_fid: usize::MAX,
            placed_by: vec![],
            prop_writes_by: vec![],
            warning_fids: vec![],
        }
    }

    fn err(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn warn(&mut self, d: Diagnostic) {
        self.warnings.push(d);
        self.warning_fids.push(self.cur_fid);
    }

    fn show(&self, t: &Ty) -> String {
        show(t, self)
    }

    fn text(&self, span: Span) -> String {
        self.src.slice(span).to_string()
    }

    /// How a suggestion says to write `suffix` after the expression at `span`.
    fn add_after(&self, span: Span, suffix: &str) -> String {
        let text = self.text(span);
        let (whole, edits) = self.src.with_suffix(span, suffix);
        if edits.len() > 1 {
            return format!("change `{}` to `{}`", text, whole);
        }
        format!("add `{}` after `{}`", suffix, text)
    }

    fn line_of(&self, span: Span) -> usize {
        self.src.line_col(span.lo).0
    }

    pub fn is_owned(&self, t: &Ty) -> bool {
        match t {
            // A type parameter may stand for an owned type, so it is treated as one.
            Ty::String | Ty::List(_) | Ty::Boxed(_) | Ty::Error | Ty::Param(_) | Ty::Any(_) | Ty::Fn(..) | Ty::Shared(..) | Ty::Weak(..) | Ty::Task(_) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) | Ty::Map(..) | Ty::Set(_) | Ty::CString => true,
            Ty::Option(e) | Ty::Array(e, _) => self.is_owned(e),
            Ty::Result(a, b) => self.is_owned(a) || self.is_owned(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.is_owned(t)),
            Ty::Struct(id) => self.structs[*id].owned,
            Ty::Enum(id) => self.enums[*id].owned,
            _ => false,
        }
    }

    fn add_ref(&mut self, sym: Sym, span: Span) {
        self.add_ref_quietly(sym, span);
        self.check_stability(sym, span);
    }

    /// A use that never warns about `@deprecated` or `@experimental`.
    fn add_ref_quietly(&mut self, sym: Sym, span: Span) {
        if self.index.is_some() {
            self.index_refs.push((sym, span));
        }
        self.refs.entry(sym).or_default().push(span);
    }

    // ---------- declarations ----------

    /// Checks the tests of these modules (by their place in the program) with those of the
    /// entry file.
    pub fn with_tests_of(mut self, modules: Vec<usize>) -> Self {
        self.tests_of = modules;
        self
    }

    /// Checks a program of one or more files; the first is the entry file.
    pub fn run_modules(mut self, mods: &'a [crate::modules::Module], test_mode: bool) -> (Option<ir::Program>, Vec<Diagnostic>) {
        self.run_keep(mods, test_mode).0
    }

    /// Checks a program as `run_modules` does, keeping what was learnt for checking changed
    /// function bodies again (`check/hot.rs`). With the program, its warnings by the function
    /// whose body gave them (`usize::MAX` for none), and what the type arguments of generic
    /// functions need of them (`typeargs.rs`).
    pub fn run_keep(&mut self, mods: &'a [crate::modules::Module], test_mode: bool) -> ((Option<ir::Program>, Vec<Diagnostic>), Vec<(usize, Diagnostic)>, Option<crate::typeargs::Needs>) {
        let check_started = std::time::Instant::now();
        let names: Vec<String> = mods.iter().map(|m| m.name.clone()).collect();
        let progs: Vec<&'a ast::Program> = mods.iter().map(|m| &m.ast).collect();
        self.module_names = names.clone();
        self.module_prefixes = mods.iter().map(|m| m.c_prefix.clone()).collect();
        self.module_links = mods.iter().map(|m| m.links.clone()).collect();
        self.module_roots = mods.iter().map(|m| m.root.clone()).collect();
        self.own_items = names.iter().map(|_| HashMap::new()).collect();
        self.saved_scopes = names.iter().map(|_| Scope::default()).collect();
        self.file_module = vec![0; self.src.files.len()];
        for (m, p) in progs.iter().enumerate() {
            for item in &p.items {
                let f = self.src.file_index(item_span(item).lo);
                self.file_module[f] = m;
            }
        }
        // The methods written for component types belong to the module of the type.
        for (m, module) in mods.iter().enumerate() {
            for &lo in &module.generated {
                let f = self.src.file_index(lo);
                self.file_module[f] = m;
                self.generated_files.push(f);
            }
        }
        self.module_settings = mods.iter().map(|m| m.settings).collect();
        self.stability_imports(mods);
        for (m, p) in progs.iter().enumerate() {
            self.enter(m);
            self.collect(p, m);
        }
        for (m, p) in progs.iter().enumerate() {
            self.enter(m);
            self.link_imports(p);
        }
        self.enter(0);
        self.resolve_bounds(0);
        self.resolve_interfaces();
        self.find_ui_component();
        let before_methods = self.tparams.len();
        self.resolve_fields();
        // Methods' own type parameters, `fn visit<M: Measure>(mut self, ...)`, are made with the
        // methods, after the bounds of the others were resolved.
        self.resolve_bounds(before_methods);
        self.enter(0);
        self.compute_owned();
        self.check_recursive_types();
        self.resolve_signatures();
        self.check_froms();
        self.check_stability_attrs(&progs);
        self.check_implements();
        self.check_components();
        self.check_field_views();
        // Sized before the constants: a closure in one (an error) is a function too.
        self.out = (0..self.fns.len()).map(|_| None).collect();
        for i in 0..self.consts.len() {
            self.check_const(i);
        }
        for i in 0..self.fns.len() {
            self.check_fn(i);
        }
        self.cur_fid = usize::MAX;
        self.finish_index();
        self.check_naming();
        self.enter(0);
        let main = self.globals.get("main").and_then(|s| if let Sym::Fn(f) = s { Some(*f) } else { None });
        let has_tests = self.fns.iter().any(|f| f.test_name.is_some());
        {
            match main {
                None if test_mode => {}
                None => {
                    let end = self.src.text.len() as u32;
                    // A file of tests is run by `uni test`, which needs no `main`.
                    let label = if has_tests { "a program starts at `fn main()`; `uni test` runs the tests of a file without one" } else { "a program starts at `fn main()`" };
                    self.err(Diagnostic::new("E0502", "the program has no `main` function", Span::empty_at(end.min(0)), label));
                }
                Some(f) => {
                    let info = &self.fns[f];
                    let ok_ret = info.ret == Ty::Void || info.ret == Ty::Result(Box::new(Ty::Void), Box::new(Ty::Error));
                    if !info.params.is_empty() || !ok_ret {
                        let span = info.span;
                        let label = if !info.params.is_empty() {
                            "command-line arguments come from `os.args()`".to_string()
                        } else {
                            format!("`main` cannot return `{}`", self.show(&info.ret))
                        };
                        let mut d = Diagnostic::new("E0503", "`main` must be `fn main()` or `fn main(): Result<void>`", span, label);
                        if let Some(rs) = info.ret_span {
                            d = d.related(rs, "declared return type");
                        }
                        self.err(d);
                    }
                }
            }
        }
        self.report_prop_writes();
        // An error in the methods written for a component type comes from a mistake in the
        // type, which is reported there; one found only there is the compiler's own.
        let mut owners = std::mem::take(&mut self.warning_fids);
        if !self.generated_files.is_empty() {
            let generated = self.generated_files.clone();
            let src = self.src;
            let inside = |d: &Diagnostic| generated.contains(&src.file_index(d.span.lo));
            if self.diags.iter().any(|d| !inside(d)) {
                self.diags.retain(|d| !inside(d));
            }
            let kept: Vec<bool> = self.warnings.iter().map(|d| !inside(d)).collect();
            let mut k = kept.iter();
            self.warnings.retain(|_| *k.next().unwrap());
            let mut k = kept.iter();
            owners.retain(|_| *k.next().unwrap());
        }
        // Warnings come with the errors, or alone with a program that builds.
        let mut warnings = std::mem::take(&mut self.warnings);
        let owned_warnings: Vec<(usize, Diagnostic)> = owners.into_iter().zip(warnings.iter().cloned()).collect();
        if !self.diags.is_empty() {
            let mut d = std::mem::take(&mut self.diags);
            d.append(&mut warnings);
            crate::diag::normalize(&mut d);
            return ((None, d), owned_warnings, None);
        }
        let structs = self
            .structs
            .iter()
            .map(|s| ir::StructDef {
                name: s.decl.name.name.clone(),
                c_name: type_c_name(&self.prefix_of(s.decl.name.span), &s.decl.name.name),
                fields: s.fields.iter().map(|f| ir::Field { name: f.name.clone(), ty: f.ty.clone() }).collect(),
                template: s.template.clone(),
                tparams: s.tparams.clone(),
                methods: s.methods.clone(),
                display: false,
                display_fn: None,
                drop_fn: None,
                copy_fn: None,
            })
            .collect();
        let enums = self
            .enums
            .iter()
            .map(|e| ir::EnumDef {
                name: type_c_name(&self.prefix_of(e.span), &e.name),
                template: e.template.clone(),
                tparams: e.tparams.clone(),
                variants: e
                    .variants
                    .iter()
                    .map(|v| ir::VariantDef {
                        name: v.name.clone(),
                        fields: v.fields.iter().map(|f| ir::Field { name: f.name.clone(), ty: f.ty.clone() }).collect(),
                    })
                    .collect(),
                methods: e.methods.clone(),
                display: false,
                display_fn: None,
                drop_fn: None,
                copy_fn: None,
            })
            .collect();
        let mut structs: Vec<ir::StructDef> = structs;
        let mut enums: Vec<ir::EnumDef> = enums;
        for (i, s) in structs.iter_mut().enumerate() {
            let t = match &s.template {
                Some((t, _)) => *t,
                None => i,
            };
            s.display = self.display_types.contains(&(true, t));
        }
        for (i, e) in enums.iter_mut().enumerate() {
            let t = match &e.template {
                Some((t, _)) => *t,
                None => i,
            };
            e.display = self.display_types.contains(&(false, t));
        }
        let interfaces = self
            .ifaces
            .iter()
            .map(|i| ir::IfaceDef {
                name: format!("{}{}", self.prefix_of(i.span), i.name),
                methods: i
                    .methods
                    .iter()
                    .map(|m| ir::IfaceMethod {
                        name: m.name.clone(),
                        // An async method's table entry takes the copies its task keeps, and gives the task.
                        params: m.params.iter().zip(&m.copied).map(|(p, c)| match c {
                            Some(t) => (ParamMode::Own, t.clone()),
                            None => (p.1, p.2.clone()),
                        }).collect(),
                        ret: if m.is_async { Ty::Task(Box::new(m.ret.clone())) } else { m.ret.clone() },
                        self_mode: m.self_mode,
                    })
                    .collect(),
            })
            .collect();
        let param_names: Vec<String> = self.tparams.iter().map(|t| t.name.clone()).collect();
        let copied: Vec<Vec<bool>> = self.fns.iter().map(|f| f.params.iter().map(|p| p.copied.is_some()).collect()).collect();
        let names = crate::typeargs::Names {
            structs: self.structs.iter().map(|s| s.name.clone()).collect(),
            enums: self.enums.iter().map(|e| e.name.clone()).collect(),
            params: param_names.clone(),
            ifaces: self.ifaces.iter().map(|i| i.name.clone()).collect(),
        };
        // `@bench` functions of the entry file, for `uni bench`.
        let benches = (0..self.fns.len()).filter(|&i| self.fns[i].owner.is_none() && self.src.file_index(self.fns[i].span.lo) == 0 && self.fns[i].decl.is_some_and(|d| d.attrs.iter().any(|a| a.name == "bench"))).collect();
        let fns: Vec<ir::Function> = std::mem::take(&mut self.out).into_iter().map(|f| f.unwrap()).collect();
        let tests = fns.iter().enumerate().filter(|(_, f)| f.is_test.is_some()).map(|(i, _)| i).collect();
        let c_records = match &self.c_items {
            Some(p) => p.records.iter().map(|(n, r)| (n.clone(), r.fields.iter().filter_map(|(f, t)| t.as_ref().ok().map(|t| (f.clone(), t.clone()))).collect())).collect(),
            None => HashMap::new(),
        };
        let c_fn_params = self.c_items.as_ref().map(|p| p.fn_params.clone()).unwrap_or_default();
        let program = ir::Program {
            structs,
            enums,
            fns,
            tests,
            skip_waits: std::mem::take(&mut self.skip_waits),
            benches,
            main,
            interfaces,
            param_names,
            vtables: vec![],
            method_targs: self.method_targs.clone(),
            uses_async: self.uses_async,
            c_headers: self.c_headers.clone(),
            c_links: self.c_links.clone(),
            c_records,
            c_fn_params,
        };
        crate::timings::add("check", check_started.elapsed());
        let (mut targs, needs) = crate::timings::time("typeargs", || crate::typeargs::check_keep(&program, &copied, &names));
        if !targs.is_empty() {
            crate::diag::normalize(&mut targs);
            return ((None, targs), owned_warnings, None);
        }
        let mut moves = crate::timings::time("moves", || crate::moves::check(&program, self.src));
        if !moves.is_empty() {
            moves.append(&mut warnings);
            crate::diag::normalize(&mut moves);
            return ((None, moves), owned_warnings, None);
        }
        crate::diag::normalize(&mut warnings);
        ((Some(program), warnings), owned_warnings, Some(needs))
    }

    fn declare(&mut self, name: &ast::Ident, sym: Sym) {
        if PRELUDE.contains(&name.name.as_str()) || BUILTIN_TYPES.contains(&name.name.as_str()) {
            self.err(Diagnostic::new(
                "E0112",
                format!("`{}` is a built-in name and cannot be declared again", name.name),
                name.span,
                "choose another name",
            ));
            self.taken_names.insert(name.name.clone());
            return;
        }
        // A function may have the name of an imported module, which is only written before a dot.
        let beside_module = matches!((self.globals.get(&name.name), sym), (Some(Sym::Module(_)), Sym::Fn(_)));
        if let (Some(prev), false) = (self.globals.get(&name.name), beside_module) {
            let prev_span = self.sym_span(*prev);
            self.err(
                Diagnostic::new("E0112", format!("`{}` is declared twice", name.name), name.span, "declared again here")
                    .related(prev_span, "first declared here"),
            );
            return;
        }
        self.globals.insert(name.name.clone(), sym);
        let public = self.next_public;
        let m = self.cur_module;
        self.own_items[m].insert(name.name.clone(), (sym, public, name.span));
    }

    /// Switches to the scope of module `m`; returns the module that was current.
    fn enter(&mut self, m: usize) -> usize {
        let prev = self.cur_module;
        if m == prev {
            return prev;
        }
        let cur = Scope {
            globals: std::mem::take(&mut self.globals),
            modules: std::mem::take(&mut self.modules),
            imports: std::mem::take(&mut self.imports),
            c_aliases: std::mem::take(&mut self.c_aliases),
        };
        self.saved_scopes[prev] = cur;
        let next = std::mem::take(&mut self.saved_scopes[m]);
        self.globals = next.globals;
        self.modules = next.modules;
        self.imports = next.imports;
        self.c_aliases = next.c_aliases;
        self.cur_module = m;
        prev
    }

    /// The module whose file holds `span`.
    fn module_at(&self, span: Span) -> usize {
        self.file_module.get(self.src.file_index(span.lo)).copied().unwrap_or(0)
    }

    fn prefix_of(&self, span: Span) -> String {
        self.module_prefixes.get(self.module_at(span)).cloned().unwrap_or_default()
    }

    /// The prefix that keeps C names of a module apart from those of other modules.
    fn c_prefix(&self) -> String {
        self.module_prefixes.get(self.cur_module).cloned().unwrap_or_default()
    }

    /// `import a.b`, `import a.b as x` and `import a.b.{p, q as r}`.
    fn link_imports(&mut self, prog: &'a ast::Program) {
        for item in &prog.items {
            let ast::Item::Import(imp) = item else { continue };
            if imp.c_header.is_some() || imp.path.is_empty() {
                continue;
            }
            let name: String = imp.path.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(".");
            let Some(target) = self.module_links[self.cur_module].get(&imp.span.lo).copied() else { continue };
            if target == self.cur_module {
                self.err(Diagnostic::new("E0501", format!("module `{}` imports itself", name), imp.span, "remove this import"));
                continue;
            }
            self.next_public = false;
            match &imp.names {
                None => {
                    let last = imp.alias.clone().unwrap_or_else(|| imp.path.last().unwrap().clone());
                    self.imports.insert(last.name.clone(), target);
                    if let Some(Sym::Fn(_)) = self.globals.get(&last.name) {
                        continue;
                    }
                    if let Some(prev) = self.globals.get(&last.name).copied() {
                        self.imports.remove(&last.name);
                        let at = self.sym_span(prev);
                        let mut d = Diagnostic::new("E0112", format!("`{}` is already declared in this file", last.name), last.span, "imported here");
                        if at != Span::default() {
                            d = d.related(at, "declared here");
                        }
                        self.err(d.suggestion(format!("rename the import: `import {} as {}_module`", name, last.name), vec![edit(Span::empty_at(imp.span.hi), format!(" as {}_module", last.name))]));
                        continue;
                    }
                    self.globals.insert(last.name.clone(), Sym::Module(target));
                }
                Some(list) => {
                    for (n, alias) in list {
                        let Some(sym) = self.module_item(target, n) else { continue };
                        self.add_ref(sym, n.span);
                        let local = alias.as_ref().unwrap_or(n);
                        if let Some(prev) = self.globals.get(&local.name).copied() {
                            let at = self.sym_span(prev);
                            self.err(
                                Diagnostic::new("E0112", format!("`{}` is already declared in this file", local.name), local.span, "imported here")
                                    .related(at, "declared here"),
                            );
                            continue;
                        }
                        self.globals.insert(local.name.clone(), sym);
                    }
                }
            }
        }
    }

    /// A `pub` item of another module, reporting E0505 or E0506 when it is missing or private.
    fn module_item(&mut self, m: usize, name: &ast::Ident) -> Option<Sym> {
        match self.own_items[m].get(&name.name).copied() {
            Some((sym, true, _)) => Some(sym),
            Some((_, false, at)) => {
                let mname = self.module_label(at);
                let sym = self.own_items[m][&name.name].0;
                let start = self.item_start(sym, at);
                let mut d = Diagnostic::new("E0506", format!("`{}` is private to module `{}`", name.name, mname), name.span, "used here").related(at, "declared here without `pub`");
                // The standard library and dependencies are not this project's to change.
                if self.module_editable(m) {
                    d = d.fix(format!("add `pub` before `{}` in {}", name.name, self.src.path_of(at.lo)), vec![edit(Span::empty_at(start), "pub ")]);
                }
                self.err(d);
                // Reported; checking goes on as if it were public, so nothing else is reported for it.
                Some(sym)
            }
            None => {
                let mname = self.module_names[m].clone();
                let candidates: Vec<(String, Option<Span>)> =
                    self.own_items[m].iter().filter(|(_, v)| v.1).map(|(k, v)| (k.clone(), Some(v.2))).collect();
                let mut d = Diagnostic::new("E0505", format!("module `{}` has no item `{}`", mname, name.name), name.span, "not declared there");
                if let Some((best, _)) = closest(&name.name, &candidates) {
                    let line = self.line_of(name.span);
                    d = d.suggestion(format!("change `{}` to `{}` on line {}", name.name, best, line), vec![edit(name.span, best.clone())]);
                }
                self.err(d);
                None
            }
        }
    }

    /// Where `pub` goes for an item: before its attributes and keyword.
    fn item_start(&self, sym: Sym, name_span: Span) -> u32 {
        match sym {
            Sym::Fn(f) => self.fns[f].decl.map(|d| d.attrs.first().map(|a| a.span.lo).unwrap_or(d.span.lo)).unwrap_or(name_span.lo),
            _ => {
                // `struct Name`, `enum Name`, `const NAME`, `interface Name`: back to the keyword.
                let text = &self.src.text[..name_span.lo as usize];
                let trimmed = text.trim_end();
                let kw_start = trimmed.rfind(|c: char| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
                kw_start as u32
            }
        }
    }

    /// Whether a fix may change the files of module `m`: not those of the standard library
    /// or of a dependency.
    fn module_editable(&self, m: usize) -> bool {
        let p = self.module_prefixes.get(m).map(|p| p.as_str()).unwrap_or("");
        let dependency = p.strip_prefix("pkg").map(|r| r.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(false);
        !p.starts_with(crate::modules::STD_PREFIX) && !dependency
    }

    /// Whether the code being checked may use a member of a type declared at `decl`: one
    /// marked `pub`, or one declared in the same module.
    fn member_visible(&self, decl: Span, public: bool) -> bool {
        public || self.module_at(decl) == self.cur_module
    }

    fn field_public(&self, sid: usize, fi: usize) -> bool {
        let name = &self.structs[sid].fields[fi].name;
        self.structs[sid].decl.fields.iter().any(|f| f.name.name == *name && f.public)
    }

    /// Reports E0508 when field `fi` of struct `sid` cannot be used here.
    fn check_field_visible(&mut self, sid: usize, fi: usize, use_span: Span) {
        let decl = self.structs[sid].fields[fi].span;
        if self.member_visible(decl, self.field_public(sid, fi)) {
            return;
        }
        let (name, tname) = (self.structs[sid].fields[fi].name.clone(), self.structs[sid].decl.name.name.clone());
        let d = self.private_member("field", &name, &tname, use_span, decl, decl.lo);
        self.err(d);
    }

    /// Reports E0508 when method or static function `f` cannot be called here.
    fn check_fn_visible(&mut self, f: usize, use_span: Span, label: &str) {
        let decl = self.fns[f].span;
        if self.member_visible(decl, self.fns[f].public) {
            return;
        }
        let is_method = self.fns[f].params.first().map(|p| p.is_self).unwrap_or(false);
        let tname = match &self.fns[f].owner {
            Some(Ty::Struct(sid)) => self.structs[*sid].decl.name.name.clone(),
            Some(Ty::Enum(eid)) => self.enums[*eid].decl.name.name.clone(),
            _ => String::new(),
        };
        let at = self.fns[f].decl.map(|d| d.span.lo).unwrap_or(decl.lo);
        let name = self.fns[f].name.clone();
        let mut d = self.private_member(if is_method { "method" } else { "function" }, &name, &tname, use_span, decl, at);
        d.label = label.to_string();
        self.err(d);
    }

    /// The name of the module that declares `decl`, as messages show it.
    fn module_label(&self, decl: Span) -> String {
        match self.module_names.get(self.module_at(decl)) {
            Some(n) if !n.is_empty() => n.clone(),
            // The file the check started at has no name: the one another file would import it by.
            _ => {
                let path = self.src.path_of(decl.lo);
                let canon = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
                let file = canon(std::path::Path::new(path)).with_extension("");
                match self.module_roots.first().and_then(|r| file.strip_prefix(canon(r)).ok()) {
                    Some(p) => p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("."),
                    None => path.to_string(),
                }
            }
        }
    }

    /// E0508: a member of a type used outside the module that declares it, with a fix that
    /// adds `pub` at `insert_at` when that module is part of this project.
    fn private_member(&self, what: &str, name: &str, tname: &str, use_span: Span, decl: Span, insert_at: u32) -> Diagnostic {
        let m = self.module_at(decl);
        let mname = self.module_label(decl);
        let mut d = Diagnostic::new("E0508", format!("{} `{}` of `{}` is private to module `{}`", what, name, tname, mname), use_span, "used here")
            .related(decl, "declared here without `pub`");
        if self.module_editable(m) {
            d = d.fix(format!("add `pub` before `{}` in {}", name, self.src.path_of(decl.lo)), vec![edit(Span::empty_at(insert_at), "pub ")]);
        }
        d
    }

    fn new_tparams(&mut self, generics: &'a [ast::Generic]) -> Vec<u32> {
        let mut out = vec![];
        for g in generics {
            let id = self.tparams.len() as u32;
            self.tparams.push(TParam { name: g.name.name.clone(), span: g.name.span, bounds: vec![], decl: &g.bounds });
            out.push(id);
        }
        out
    }

    fn scope_of(&self, params: &[u32]) -> HashMap<String, u32> {
        params.iter().map(|&p| (self.tparams[p as usize].name.clone(), p)).collect()
    }

    /// Resolves the bounds of the type parameters made from `from` on.
    fn resolve_bounds(&mut self, from: usize) {
        for p in from..self.tparams.len() {
            self.enter(self.module_at(self.tparams[p].span));
            let decl = self.tparams[p].decl;
            let mut bounds = vec![];
            for b in decl {
                match b {
                    ast::TypeExpr::Named { name, args, .. } if args.is_empty() => match name.name.as_str() {
                        "Eq" => bounds.push(Bound::Eq),
                        "Ord" => bounds.push(Bound::Ord),
                        "Hash" => bounds.push(Bound::Hash),
                        // Every type can be printed, so `T: Display` asks for nothing more.
                        "Display" => {}
                        "Iterator" => self.err(unsupported("the `Iterator` interface", name.span)),
                        other => match self.globals.get(other).copied() {
                            Some(Sym::Iface(i)) => {
                                self.add_ref(Sym::Iface(i), name.span);
                                bounds.push(Bound::Iface(i))
                            }
                            _ => self.err(Diagnostic::new("E0111", format!("unknown interface `{}`", other), name.span, "a bound must be an interface")),
                        },
                    },
                    ast::TypeExpr::Qualified(m, n, args, _) if args.is_empty() => {
                        if let Some(i) = self.qualified_iface(m, n) {
                            bounds.push(Bound::Iface(i));
                        }
                    }
                    other => self.err(Diagnostic::new("E0111", "a bound must be the name of an interface", other.span(), "not an interface")),
                }
            }
            self.tparams[p].bounds = bounds;
        }
    }

    fn resolve_interfaces(&mut self) {
        for i in 0..self.ifaces.len() {
            self.enter(self.module_at(self.ifaces[i].span));
            let decl = self.ifaces[i].decl;
            if !decl.generics.is_empty() {
                self.err(unsupported("generic interfaces", decl.name.span));
            }
            let mut methods = vec![];
            let mut seen: Vec<&str> = vec![];
            for m in &decl.methods {
                if seen.contains(&m.name.name.as_str()) {
                    self.err(Diagnostic::new("E0112", format!("`{}` is declared twice in `{}`", m.name.name, decl.name.name), m.name.span, "declared again here"));
                }
                seen.push(&m.name.name);
                if !m.generics.is_empty() {
                    self.err(unsupported("generic interface methods", m.name.span));
                }
                if let Some(r) = m.ret_ref {
                    self.err(unsupported("returned views in interfaces", r));
                }
                let mut params = m.params.iter();
                let self_mode = match params.next() {
                    Some(p) if p.is_self => p.mode,
                    _ => {
                        self.err(Diagnostic::new("E0134", format!("interface methods take `self` first; `{}` does not", m.name.name), m.name.span, "add `self` as the first parameter"));
                        ParamMode::Read
                    }
                };
                let blocking = m.attrs.iter().any(|a| a.name == "blocking");
                for a in &m.attrs {
                    if a.name != "blocking" {
                        self.err(Diagnostic::new("E0006", format!("unknown attribute `@{}` on an interface method", a.name), a.span, "an interface method may only be `@blocking`"));
                    }
                }
                if m.is_async && blocking {
                    self.err(Diagnostic::new("E0703", "an async function cannot be `@blocking`", m.name.span, "waiting would stop every other task"));
                }
                if m.is_async && self_mode == ParamMode::Mut {
                    self.err(Diagnostic::new("E0705", "an async method cannot take `mut self`", m.name.span, "the task keeps its arguments until it finishes, after its caller has moved on"));
                }
                let mut ps = vec![];
                let mut defaults = vec![];
                let mut copied = vec![];
                for p in params {
                    let ty = match &p.ty {
                        Some(t) => self.resolve_type(t),
                        None => Ty::Poison,
                    };
                    let copy = if m.is_async && p.mode == ParamMode::Read { self.task_copy(&ty) } else { None };
                    // The rules of an async function's parameters.
                    if m.is_async && !ty.is_poison() {
                        let seen = if copy.is_some() { copy.clone().unwrap() } else { ty.clone() };
                        let bad = p.mode == ParamMode::Mut
                            || (p.mode == ParamMode::Read && copy.is_none() && self.is_owned(&ty))
                            || is_view_type(&seen)
                            || matches!(seen, Ty::Iter(_))
                            || (p.mode == ParamMode::Read && matches!(seen, Ty::Fn(..)));
                        if bad {
                            let shown = self.show(&ty);
                            self.err(Diagnostic::new(
                                "E0705",
                                format!("an async method cannot take `{}{}: {}`", if p.mode == ParamMode::Mut { "mut " } else { "" }, p.name.name, shown),
                                p.span,
                                "the task keeps its arguments until it finishes, so they must own their data",
                            ));
                        }
                    }
                    ps.push((p.name.name.clone(), p.mode, ty));
                    defaults.push(p.default.as_ref());
                    copied.push(copy);
                }
                let ret = match &m.ret {
                    Some(t) => self.resolve_type(t),
                    None => Ty::Void,
                };
                if m.is_async {
                    self.uses_async = true;
                }
                methods.push(IfaceMethodInfo { name: m.name.name.clone(), span: m.name.span, self_mode, params: ps, defaults, copied, ret, is_async: m.is_async, blocking });
            }
            self.ifaces[i].methods = methods;
        }
    }

    /// The type parameters of a struct or its instance, mapped to the instance's arguments.
    fn enum_subst(&self, eid: usize) -> HashMap<u32, Ty> {
        match &self.enums[eid].template {
            Some((tid, args)) => self.enums[*tid].tparams.iter().cloned().zip(args.iter().cloned()).collect(),
            None => HashMap::new(),
        }
    }

    /// The enum for `Template<args>`, created on first use; `span` is where it is used.
    fn enum_instance(&mut self, tid: usize, args: Vec<Ty>, span: Span) -> usize {
        let params = self.enums[tid].tparams.clone();
        if args.iter().zip(&params).all(|(a, p)| *a == Ty::Param(*p)) {
            return tid;
        }
        if let Some(&id) = self.enum_instances.get(&(tid, args.clone())) {
            // Made first where its errors were thrown away, as while type arguments are
            // inferred: each use is checked.
            if self.enums[id].filled {
                self.enum_view_field(id, span);
            }
            return id;
        }
        let id = self.enums.len();
        self.enum_instances.insert((tid, args.clone()), id);
        let shown: Vec<String> = args.iter().map(|a| self.show(a)).collect();
        let t = &self.enums[tid];
        let info = EnumInfo {
            name: format!("{}<{}>", t.decl.name.name, shown.join(", ")),
            span: t.span,
            variants: vec![],
            methods: t.methods.clone(),
            owned: false,
            decl: t.decl,
            implements: t.implements.clone(),
            tparams: vec![],
            template: Some((tid, args)),
            filled: false,
        };
        self.enums.push(info);
        if self.fields_resolved {
            self.fill_enum_instance(id, Some(span));
        }
        id
    }

    fn fill_enum_instance(&mut self, id: usize, use_span: Option<Span>) {
        if self.enums[id].filled {
            return;
        }
        self.enums[id].filled = true;
        let Some((tid, _)) = self.enums[id].template.clone() else { return };
        let map = self.enum_subst(id);
        let tv: Vec<(String, Span, Vec<(String, Span, Ty, Span, Option<&'a ast::Expr>)>)> = self.enums[tid]
            .variants
            .iter()
            .map(|v| (v.name.clone(), v.span, v.fields.iter().map(|f| (f.name.clone(), f.span, f.ty.clone(), f.ty_span, f.default)).collect()))
            .collect();
        let mut variants = vec![];
        for (name, span, fields) in tv {
            let fields = fields.into_iter().map(|(n, s, t, ts, d)| FieldInfo { name: n, span: s, ty: self.subst(&t, &map), ty_span: ts, default: d }).collect();
            variants.push(VariantInfo { name, span, fields });
        }
        let owned = variants.iter().any(|v: &VariantInfo| v.fields.iter().any(|f| self.is_owned(&f.ty))) || self.enums[tid].methods.contains_key("drop");
        self.enums[id].variants = variants;
        self.enums[id].owned = owned;
        self.enums[id].methods = self.enums[tid].methods.clone();
        self.enums[id].implements = self.enums[tid].implements.clone();
        if let Some(us) = use_span {
            self.enum_view_field(id, us);
        }
    }

    /// As for structs (`fill_instance`): an instance of a generic enum whose variant would
    /// hold a view is E0302, reported once where it is used.
    fn enum_view_field(&mut self, id: usize, us: Span) {
        let Some(f) = self.enums[id].variants.iter().flat_map(|v| &v.fields).find(|f| is_view_type(&f.ty)) else { return };
        if self.diags.iter().any(|d| d.code == "E0302" && d.span == us) {
            return;
        }
        let shown = self.show(&f.ty);
        let ename = self.enums[id].name.clone();
        let fspan = f.span;
        self.err(Diagnostic::new("E0302", format!("`{}` would store the view type `{}` in a field", ename, shown), us, "a view cannot be stored").related(fspan, "this field"));
    }

    /// The instance a generic enum's variant belongs to, from the expected type; `None` when it
    /// has to be inferred from the values.
    fn enum_target(&self, eid: usize, exp: Option<&Ty>) -> Option<usize> {
        if self.enums[eid].tparams.is_empty() {
            return Some(eid);
        }
        if let Some(Ty::Enum(e)) = exp.map(|t| match t {
            Ty::Option(i) => &**i,
            Ty::Result(i, _) => &**i,
            o => o,
        }) {
            if self.enums[*e].template.as_ref().map(|(t, _)| *t == eid).unwrap_or(false) {
                return Some(*e);
            }
        }
        // Inside the enum's own methods its parameters are in scope.
        let params = &self.enums[eid].tparams;
        if params.iter().all(|p| self.generic_scope.values().any(|q| q == p)) {
            return Some(eid);
        }
        None
    }

    fn struct_subst(&self, sid: usize) -> HashMap<u32, Ty> {
        match &self.structs[sid].template {
            Some((tid, args)) => self.structs[*tid].tparams.iter().cloned().zip(args.iter().cloned()).collect(),
            None => HashMap::new(),
        }
    }

    /// The struct for `Template<args>`, created on first use.
    fn instance(&mut self, tid: usize, args: Vec<Ty>, span: Span) -> usize {
        let params = self.structs[tid].tparams.clone();
        if args.iter().zip(&params).all(|(a, p)| *a == Ty::Param(*p)) {
            return tid;
        }
        if let Some(&id) = self.instances.get(&(tid, args.clone())) {
            return id;
        }
        let id = self.structs.len();
        self.instances.insert((tid, args.clone()), id);
        let shown: Vec<String> = args.iter().map(|a| self.show(a)).collect();
        let name = format!("{}<{}>", self.structs[tid].decl.name.name, shown.join(", "));
        let decl = self.structs[tid].decl;
        let methods = self.structs[tid].methods.clone();
        let implements = self.structs[tid].implements.clone();
        self.structs.push(StructInfo {
            name,
            span: self.structs[tid].span,
            fields: vec![],
            methods,
            owned: false,
            decl,
            tparams: vec![],
            template: Some((tid, args)),
            implements,
            filled: false,
        });
        if self.fields_resolved {
            self.fill_instance(id, Some(span));
        }
        id
    }

    fn fill_instance(&mut self, id: usize, use_span: Option<Span>) {
        if self.structs[id].filled {
            return;
        }
        self.structs[id].filled = true;
        let Some((tid, _)) = self.structs[id].template.clone() else { return };
        let map = self.struct_subst(id);
        let tfields: Vec<(String, Span, Ty, Span, Option<&'a ast::Expr>)> =
            self.structs[tid].fields.iter().map(|f| (f.name.clone(), f.span, f.ty.clone(), f.ty_span, f.default)).collect();
        let mut fields = vec![];
        for (name, span, ty, ty_span, default) in tfields {
            let t = self.subst(&ty, &map);
            fields.push(FieldInfo { name, span, ty: t, ty_span, default });
        }
        if let Some(us) = use_span {
            if let Some(f) = fields.iter().find(|f| is_view_type(&f.ty)) {
                let shown = self.show(&f.ty);
                let sname = self.structs[id].name.clone();
                let fspan = f.span;
                self.err(
                    Diagnostic::new("E0302", format!("`{}` would store the view type `{}` in a field", sname, shown), us, "a view cannot be stored")
                        .related(fspan, "this field"),
                );
            }
        }
        let owned = fields.iter().any(|f| self.is_owned(&f.ty)) || self.structs[tid].methods.contains_key("drop");
        self.structs[id].fields = fields;
        self.structs[id].owned = owned;
        self.structs[id].methods = self.structs[tid].methods.clone();
        self.structs[id].implements = self.structs[tid].implements.clone();
    }

    /// Replaces type parameters in `t`.
    fn subst(&mut self, t: &Ty, map: &HashMap<u32, Ty>) -> Ty {
        if map.is_empty() || !self.mentions_params(t) {
            return t.clone();
        }
        match t {
            Ty::Param(p) => map.get(p).cloned().unwrap_or_else(|| t.clone()),
            Ty::Slice(e) => Ty::Slice(Box::new(self.subst(e, map))),
            Ty::Array(e, n) => Ty::Array(Box::new(self.subst(e, map)), *n),
            Ty::List(e) => Ty::List(Box::new(self.subst(e, map))),
            Ty::Boxed(e) => Ty::Boxed(Box::new(self.subst(e, map))),
            Ty::Option(e) => Ty::Option(Box::new(self.subst(e, map))),
            Ty::Range(e) => Ty::Range(Box::new(self.subst(e, map))),
            Ty::Ptr(e) => Ty::Ptr(Box::new(self.subst(e, map))),
            Ty::Result(a, b) => Ty::Result(Box::new(self.subst(a, map)), Box::new(self.subst(b, map))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.subst(t, map)).collect()),
            Ty::Fn(ps, r, m) => fn_ty(ps.iter().map(|t| self.subst(t, map)).collect(), self.subst(r, map), *m),
            Ty::Iter(e) => Ty::Iter(Box::new(self.subst(e, map))),
            Ty::Shared(e, m) => Ty::Shared(Box::new(self.subst(e, map)), *m),
            Ty::Weak(e, m) => Ty::Weak(Box::new(self.subst(e, map)), *m),
            Ty::Task(e) => Ty::Task(Box::new(self.subst(e, map))),
            Ty::Mutex(e) => Ty::Mutex(Box::new(self.subst(e, map))),
            Ty::Channel(e) => Ty::Channel(Box::new(self.subst(e, map))),
            Ty::RwLock(e) => Ty::RwLock(Box::new(self.subst(e, map))),
            Ty::Atomic(e) => Ty::Atomic(Box::new(self.subst(e, map))),
            Ty::Map(k, v) => Ty::Map(Box::new(self.subst(k, map)), Box::new(self.subst(v, map))),
            Ty::Set(e) => Ty::Set(Box::new(self.subst(e, map))),
            Ty::Struct(id) => match self.structs[*id].template.clone() {
                Some((tid, args)) => {
                    let new: Vec<Ty> = args.iter().map(|a| self.subst(a, map)).collect();
                    let span = self.structs[*id].span;
                    Ty::Struct(self.instance(tid, new, span))
                }
                None => t.clone(),
            },
            Ty::Enum(id) => match self.enums[*id].template.clone() {
                Some((tid, args)) => {
                    let new: Vec<Ty> = args.iter().map(|a| self.subst(a, map)).collect();
                    let span = self.enums[*id].span;
                    Ty::Enum(self.enum_instance(tid, new, span))
                }
                None => t.clone(),
            },
            other => other.clone(),
        }
    }

    fn mentions_params(&self, t: &Ty) -> bool {
        match t {
            Ty::Param(_) => true,
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Range(e) | Ty::Ptr(e) => self.mentions_params(e),
            Ty::Result(a, b) => self.mentions_params(a) || self.mentions_params(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.mentions_params(t)),
            Ty::Fn(ps, r, _) => ps.iter().any(|t| self.mentions_params(t)) || self.mentions_params(r),
            Ty::Iter(e) | Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Set(e) => self.mentions_params(e),
            Ty::Map(a, b) => self.mentions_params(a) || self.mentions_params(b),
            Ty::Struct(id) => self.structs[*id].template.as_ref().map(|(_, a)| a.iter().any(|t| self.mentions_params(t))).unwrap_or(false),
            Ty::Enum(id) => self.enums[*id].template.as_ref().map(|(_, a)| a.iter().any(|t| self.mentions_params(t))).unwrap_or(false),
            _ => false,
        }
    }

    fn satisfies(&self, t: &Ty, b: Bound) -> bool {
        match b {
            Bound::Iface(i) => match t {
                Ty::Struct(id) => self.structs[*id].implements.contains(&i),
                Ty::Enum(id) => self.enums[*id].implements.contains(&i),
                Ty::Param(p) => self.tparams[*p as usize].bounds.contains(&Bound::Iface(i)),
                Ty::Poison => true,
                _ => false,
            },
            Bound::Eq => self.comparable(t),
            Bound::Hash => self.hashable(t),
            Bound::Ord => self.orderable(t),
        }
    }

    fn bound_name(&self, b: Bound) -> String {
        match b {
            Bound::Iface(i) => self.ifaces[i].name.clone(),
            Bound::Eq => "Eq".into(),
            Bound::Ord => "Ord".into(),
            Bound::Hash => "Hash".into(),
        }
    }

    /// Checks that every struct and enum defines the methods of the interfaces it lists.
    fn check_implements(&mut self) {
        let mut todo: Vec<(bool, usize, &'a [ast::TypeExpr])> = vec![];
        for sid in 0..self.structs.len() {
            if self.structs[sid].template.as_ref().map(|(t, _)| *t != sid).unwrap_or(false) {
                continue;
            }
            todo.push((true, sid, &self.structs[sid].decl.implements));
        }
        for eid in 0..self.enums.len() {
            if self.enums[eid].template.as_ref().map(|(t, _)| *t != eid).unwrap_or(false) {
                continue;
            }
            todo.push((false, eid, &self.enums[eid].decl.implements));
        }
        for (is_struct, id, list) in todo {
            let at = if is_struct { self.structs[id].span } else { self.enums[id].span };
            self.enter(self.module_at(at));
            let mut ids = vec![];
            let mut display: Option<Span> = None;
            for t in list {
                match t {
                    ast::TypeExpr::Named { name, args, .. } if args.is_empty() => match self.globals.get(&name.name).copied() {
                        Some(Sym::Iface(i)) => {
                            self.add_ref(Sym::Iface(i), name.span);
                            ids.push((i, name.span));
                        }
                        _ if matches!(name.name.as_str(), "Eq" | "Ord" | "Hash") => {}
                        _ if name.name == "Display" => display = Some(name.span),
                        _ => self.err(Diagnostic::new("E0111", format!("unknown interface `{}`", name.name), name.span, "not declared")),
                    },
                    ast::TypeExpr::Qualified(m, n, args, _) if args.is_empty() => {
                        if let Some(i) = self.qualified_iface(m, n) {
                            ids.push((i, n.span));
                        }
                    }
                    // Designed in SPEC.md section 11, not built yet.
                    ast::TypeExpr::Named { name, .. } if name.name == "Iterator" => self.err(unsupported("the `Iterator` interface", name.span)),
                    other => self.err(Diagnostic::new("E0111", "expected the name of an interface", other.span(), "not an interface")),
                }
            }
            let (tname, tspan, methods) = if is_struct {
                (self.structs[id].name.clone(), self.structs[id].span, self.structs[id].methods.clone())
            } else {
                (self.enums[id].name.clone(), self.enums[id].span, self.enums[id].methods.clone())
            };
            for (i, ispan) in &ids {
                for mi in 0..self.ifaces[*i].methods.len() {
                    let m = &self.ifaces[*i].methods[mi];
                    let iname = self.ifaces[*i].name.clone();
                    let (mname, mspan) = (m.name.clone(), m.span);
                    let want = self.describe_sig(&mname, m.self_mode, &m.params.iter().map(|p| (p.1, p.2.clone())).collect::<Vec<_>>(), &m.ret);
                    let want = format!("{}{}{}", if m.blocking { "@blocking " } else { "" }, if m.is_async { "async " } else { "" }, want);
                    let (want_async, want_blocking) = (m.is_async, m.blocking);
                    let Some(&fid) = methods.get(&mname) else {
                        // A component's methods are written by the compiler; one it could not
                        // write for (a generic component) is reported as that.
                        if Some(*i) == self.ui_component.map(|c| c.0) {
                            continue;
                        }
                        let mut d = Diagnostic::new("E0131", format!("`{}` does not define `{}`, which `{}` requires", tname, mname, iname), *ispan, format!("`{}` needs `{}`", iname, want))
                            .related(mspan, "required here")
                            .related(tspan, "add the method to this type");
                        if let Some(fix) = self.missing_methods_fix(tspan, *i, &methods) {
                            d.fixes.push(fix);
                        }
                        self.err(d);
                        continue;
                    };
                    // A method an interface asks for is public, as the interface is.
                    self.fns[fid].public = true;
                    let mut got_params: Vec<(ParamMode, Ty)> = self.fns[fid].params.iter().skip(1).map(|p| (p.mode, p.ty.clone())).collect();
                    let mut got_ret = self.fns[fid].ret.clone();
                    let m = &self.ifaces[*i].methods[mi];
                    let want_params: Vec<(ParamMode, Ty)> = m.params.iter().map(|p| (p.1, p.2.clone())).collect();
                    let want_ret = m.ret.clone();
                    // A generic method implements it with the type arguments that make it match:
                    // `fn transaction<T>(self, body: fn(Tx): Result<T>): Result<T>` for one
                    // returning `Result<void>`.
                    let own = self.own_tparams(fid);
                    let mut fits = true;
                    if !own.is_empty() {
                        let mut subst = HashMap::new();
                        for ((_, g), (_, w)) in got_params.iter().zip(&want_params) {
                            self.unify(g, w, &mut subst, &own);
                        }
                        self.unify(&got_ret, &want_ret, &mut subst, &own);
                        let meets = |c: &Self, p: &u32| subst.get(p).map(|t| c.tparams[*p as usize].bounds.iter().all(|b| c.satisfies(t, *b))).unwrap_or(false);
                        if own.iter().all(|p| meets(self, p)) {
                            got_params = got_params.iter().map(|(m, t)| (*m, self.subst(t, &subst))).collect();
                            got_ret = self.subst(&got_ret, &subst);
                            let targs: Vec<Ty> = own.iter().map(|p| subst[p].clone()).collect();
                            match self.method_targs.get(&fid) {
                                Some(t) if *t != targs => fits = false,
                                _ => {
                                    self.method_targs.insert(fid, targs);
                                }
                            }
                        } else {
                            fits = false;
                        }
                    }
                    let f = &self.fns[fid];
                    let self_mode = f.params.first().filter(|p| p.is_self).map(|p| p.mode);
                    let m = &self.ifaces[*i].methods[mi];
                    let ok = fits && self_mode == Some(m.self_mode) && got_params == want_params && got_ret == want_ret && !f.ret_ref && f.is_async == want_async;
                    if !ok {
                        let fspan = f.span;
                        self.err(
                            Diagnostic::new("E0132", format!("`{}` in `{}` does not match `{}`", mname, tname, iname), fspan, format!("expected `{}`", want))
                                .related(mspan, "declared here"),
                        );
                    } else if f.blocking && !want_blocking {
                        // A call through the interface must know that it may wait.
                        let fspan = f.span;
                        self.err(
                            Diagnostic::new("E0132", format!("`{}` in `{}` is `@blocking`, but `{}` does not say so", mname, tname, iname), fspan, "it may wait, and a call through the interface would not know")
                                .related(mspan, "mark this `@blocking` too"),
                        );
                    }
                }
            }
            let list: Vec<usize> = ids.iter().map(|x| x.0).collect();
            if is_struct {
                self.structs[id].implements = list;
            } else {
                self.enums[id].implements = list;
            }
            // `implements Display`: a method `display(self): String` decides how it prints.
            if let Some(dspan) = display {
                match methods.get("display").copied() {
                    None => self.err(
                        Diagnostic::new("E0131", format!("`{}` implements `Display` but has no method `display`", tname), tspan, "add `fn display(self): String`")
                            .related(dspan, "`Display` listed here"),
                    ),
                    Some(f) => {
                        self.fns[f].public = true;
                        let ok = self.fns[f].params.len() == 1 && self.fns[f].params[0].is_self && self.fns[f].params[0].mode == ParamMode::Read && self.fns[f].ret == Ty::String;
                        if !ok {
                            let fspan = self.fns[f].span;
                            self.err(Diagnostic::new("E0132", format!("`display` in `{}` does not match `Display`", tname), fspan, "expected `fn display(self): String`"));
                        }
                    }
                }
                self.display_types.insert((is_struct, id));
            }
        }
        // Instances created so far take their template's interfaces.
        for sid in 0..self.structs.len() {
            if let Some((tid, _)) = self.structs[sid].template.clone() {
                if tid != sid {
                    self.structs[sid].implements = self.structs[tid].implements.clone();
                }
            }
        }
    }

    fn describe_sig(&self, name: &str, self_mode: ParamMode, params: &[(ParamMode, Ty)], ret: &Ty) -> String {
        let mode = |m: ParamMode| match m {
            ParamMode::Read => "",
            ParamMode::Mut => "mut ",
            ParamMode::Own => "own ",
        };
        let mut ps = vec![format!("{}self", mode(self_mode))];
        for (m, t) in params {
            ps.push(format!("{}{}", mode(*m), self.show(t)));
        }
        let r = if *ret == Ty::Void { String::new() } else { format!(": {}", self.show(ret)) };
        format!("fn {}({}){}", name, ps.join(", "), r)
    }

    fn sym_span(&self, s: Sym) -> Span {
        match s {
            Sym::Fn(i) => self.fns[i].span,
            Sym::Struct(i) => self.structs[i].span,
            Sym::Enum(i) => self.enums[i].span,
            Sym::Const(i) => self.consts[i].span,
            Sym::Variant(e, v) => self.enums[e].variants[v].span,
            Sym::Field(s, f) => self.structs[s].fields[f].span,
            Sym::Iface(i) => self.ifaces[i].span,
            Sym::TParam(p) => self.tparams[p as usize].span,
            Sym::Module(_) => Span::default(),
            Sym::Alias(i) => self.aliases[i].0.name.span,
        }
    }

    fn collect(&mut self, prog: &'a ast::Program, module: usize) {
        let mut test_count = 0;
        for (index, item) in prog.items.iter().enumerate() {
            self.next_public = prog.public.get(index).copied().unwrap_or(false);
            match item {
                ast::Item::Struct(s) => {
                    let id = self.structs.len();
                    let tparams = self.new_tparams(&s.generics);
                    let template = if tparams.is_empty() { None } else { Some((id, tparams.iter().map(|p| Ty::Param(*p)).collect())) };
                    self.structs.push(StructInfo {
                        name: s.name.name.clone(),
                        span: s.name.span,
                        fields: vec![],
                        methods: HashMap::new(),
                        owned: false,
                        decl: s,
                        tparams,
                        template,
                        implements: vec![],
                        filled: true,
                    });
                    self.declare(&s.name, Sym::Struct(id));
                }
                ast::Item::Enum(e) => {
                    let id = self.enums.len();
                    let tparams = self.new_tparams(&e.generics);
                    let template = if tparams.is_empty() { None } else { Some((id, tparams.iter().map(|p| Ty::Param(*p)).collect())) };
                    self.enums.push(EnumInfo {
                        name: e.name.name.clone(),
                        span: e.name.span,
                        variants: vec![],
                        methods: HashMap::new(),
                        owned: false,
                        decl: e,
                        implements: vec![],
                        tparams,
                        template,
                        filled: true,
                    });
                    self.declare(&e.name, Sym::Enum(id));
                }
                ast::Item::Fn(f) => {
                    let id = self.push_fn(f, None);
                    self.declare(&f.name, Sym::Fn(id));
                }
                ast::Item::Interface(i) => {
                    let id = self.ifaces.len();
                    self.ifaces.push(IfaceInfo { name: i.name.name.clone(), span: i.name.span, decl: i, methods: vec![] });
                    self.declare(&i.name, Sym::Iface(id));
                }
                ast::Item::Const(c) => {
                    let id = self.consts.len();
                    self.consts.push(ConstInfo { name: c.name.name.clone(), span: c.name.span, decl: c, state: 0, value: None });
                    self.declare(&c.name, Sym::Const(id));
                }
                // Only the entry file's tests run; another file's tests run when it is the entry.
                // `uni check` on a folder checks them here (`tests_of`).
                ast::Item::Test(_) if module != 0 && !self.tests_of.contains(&module) => {}
                ast::Item::Test(t) => {
                    for a in &t.attrs {
                        let ok = match (a.name.as_str(), &a.arg) {
                            ("serial" | "skip_waits", None) => true,
                            ("timeout", Some(n)) => n.parse::<f64>().map(|n| n > 0.0).unwrap_or(false),
                            _ => false,
                        };
                        if !ok {
                            let msg = if a.name == "timeout" { "`@timeout` takes a number of seconds, as in `@timeout(10)`".to_string() } else { format!("unknown attribute `@{}` on a test", a.name) };
                            self.err(Diagnostic::new("E0006", msg, a.span, "a test may be `@serial`, `@skip_waits` and `@timeout(SECONDS)`"));
                        }
                    }
                    test_count += 1;
                    let id = self.fns.len();
                    if t.attrs.iter().any(|a| a.name == "skip_waits") {
                        self.skip_waits.push(id);
                    }
                    self.fns.push(FnInfo {
                        name: format!("test \"{}\"", t.name),
                        span: t.span,
                        params: vec![],
                        ret: Ty::Result(Box::new(Ty::Void), Box::new(Ty::Error)),
                        ret_span: None,
                        owner: None,
                        decl: None,
                        body: Some(&t.body),
                        c_name: if module == 0 { format!("uni_test_{}", test_count) } else { format!("uni_test_{}_{}", module, test_count) },
                        test_name: Some(t.name.clone()),
                        tparams: vec![],
                        ret_ref: false,
                        is_async: false,
                        blocking: false,
                        is_unsafe: false,
                        is_extern: false,
                        export: None,
                        public: false,
                    });
                }
                ast::Item::Import(imp) => {
                    if let Some(h) = &imp.c_header {
                        if !self.c_headers.contains(h) {
                            self.c_headers.push(h.clone());
                        }
                        if let Some(l) = &imp.link {
                            if !self.c_links.contains(l) {
                                self.c_links.push(l.clone());
                            }
                        }
                        let alias = imp.alias.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "c".into());
                        self.c_aliases.entry(alias).or_insert(imp.span);
                        continue;
                    }
                    let path: Vec<&str> = imp.path.iter().map(|i| i.name.as_str()).collect();
                    let name = path.join(".");
                    if self.module_links[self.cur_module].contains_key(&imp.span.lo) {
                        // A file of the program: linked once every file is collected.
                        continue;
                    }
                    if imp.names.is_some() {
                        self.err(Diagnostic::new("E0505", format!("`{}` is a standard library module; use its items as `{}.name`", name, name), imp.span, "standard modules are used through their name"));
                        continue;
                    }
                    if !STD_MODULES.contains(&name.as_str()) || (name == "sys" && !self.c_prefix().starts_with(crate::modules::STD_PREFIX)) {
                        self.err(Diagnostic::new(
                            "E0501",
                            format!("unknown module `{}`", name),
                            imp.span,
                            "the standard library has `math`, `os`, `time`, `io`, `fs`, `process`, `random`, `date`, `json`, `encoding`, `crypto`, `compress`, `net` and `http`",
                        ));
                        continue;
                    }
                    if imp.alias.is_some() {
                        self.err(unsupported("renamed imports", imp.span));
                        continue;
                    }
                    self.modules.insert(name, imp.span);
                }
                ast::Item::Alias(a) => {
                    let id = self.aliases.len();
                    self.aliases.push((a, false));
                    self.declare(&a.name, Sym::Alias(id));
                }
            }
        }
    }

    /// The type an alias stands for, with `args` for its type parameters.
    fn alias_type(&mut self, i: usize, args: &[ast::TypeExpr], span: Span) -> Ty {
        let decl = self.aliases[i].0;
        if decl.generics.len() != args.len() {
            let want = decl.generics.len();
            self.err(Diagnostic::new(
                "E0115",
                format!("`{}` takes {} type argument{}, found {}", decl.name.name, want, if want == 1 { "" } else { "s" }, args.len()),
                span,
                "wrong number of type arguments",
            ));
            return Ty::Poison;
        }
        if self.aliases[i].1 {
            self.err(Diagnostic::new("E0119", format!("the type alias `{}` is defined in terms of itself", decl.name.name), decl.name.span, "an alias names a type; it cannot contain itself"));
            return Ty::Poison;
        }
        // The arguments are types of the place that uses the alias.
        let targs: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
        let map: HashMap<String, Ty> = decl.generics.iter().map(|g| g.name.name.clone()).zip(targs).collect();
        let prev = self.enter(self.module_at(decl.name.span));
        let saved_args = std::mem::replace(&mut self.alias_args, map);
        let saved_scope = std::mem::take(&mut self.generic_scope);
        self.aliases[i].1 = true;
        let t = self.resolve_type(&decl.ty);
        self.aliases[i].1 = false;
        self.generic_scope = saved_scope;
        self.alias_args = saved_args;
        self.enter(prev);
        t
    }

    fn push_fn(&mut self, f: &'a ast::FnDecl, owner: Option<(Ty, String)>) -> usize {
        let mut tparams = match &owner {
            Some((Ty::Struct(sid), _)) => self.structs[*sid].tparams.clone(),
            Some((Ty::Enum(eid), _)) => self.enums[*eid].tparams.clone(),
            _ => vec![],
        };
        tparams.extend(self.new_tparams(&f.generics));
        if let Some(s) = f.ret_ref {
            if f.ret_mut {
                self.err(unsupported("returned mutable views (`&mut T`)", s));
            }
        }
        for a in &f.attrs {
            if stability::STABILITY_ATTRS.contains(&a.name.as_str()) {
                // Checked with those of other declarations, in `check_stability_attrs`.
                continue;
            }
            if a.name == "export" {
                // Checked once the function is listed, in `check_export`.
            } else if !matches!(a.name.as_str(), "reorder" | "inline" | "noinline" | "blocking" | "bench") {
                self.err(Diagnostic::new(
                    "E0006",
                    format!("unknown attribute `@{}`", a.name),
                    a.span,
                    "attributes are `@reorder`, `@inline`, `@noinline`, `@blocking`, `@bench`, `@export`, `@deprecated(\"...\")` and `@experimental`",
                ));
            } else if a.arg.is_some() {
                self.err(Diagnostic::new("E0006", format!("the `@{}` attribute takes no argument", a.name), a.span, format!("write `@{}`", a.name)));
            } else if a.name == "bench" && (owner.is_some() || !f.params.is_empty() || f.ret.is_some() || f.is_async || !f.generics.is_empty()) {
                self.err(Diagnostic::new("E0006", "`@bench` is for a function with no parameters that returns nothing", a.span, "`uni bench` calls it many times and measures how long a call takes"));
            }
        }
        let prefix = self.c_prefix();
        let c_name = match &owner {
            Some((_, tname)) => format!("{}{}_{}", prefix, tname, f.name.name),
            None if f.is_extern => format!("uni_ext_{}", f.name.name),
            None => format!("fn_{}{}", prefix, f.name.name),
        };
        let id = self.fns.len();
        let owner_is_some = owner.is_some();
        self.fns.push(FnInfo {
            name: f.name.name.clone(),
            span: f.name.span,
            params: vec![],
            ret: Ty::Void,
            ret_span: f.ret.as_ref().map(|t| t.span()),
            owner: owner.map(|o| o.0),
            decl: Some(f),
            body: Some(&f.body),
            c_name,
            test_name: None,
            tparams,
            ret_ref: f.ret_ref.is_some() && !f.ret_mut,
            is_async: f.is_async,
            blocking: f.attrs.iter().any(|a| a.name == "blocking"),
            // Calling C needs `unsafe`, as for an `unsafe fn`.
            is_unsafe: f.is_unsafe || f.is_extern,
            is_extern: f.is_extern,
            export: None,
            public: f.public,
        });
        if let Some(a) = f.attrs.iter().find(|a| a.name == "export") {
            self.check_export(f, a, owner_is_some, id);
        }
        if f.is_extern {
            if !f.generics.is_empty() {
                self.err(Diagnostic::new("E0605", "an `extern fn` cannot be generic", f.name.span, "C functions have one signature"));
            }
            if f.is_async {
                self.err(Diagnostic::new("E0605", "an `extern fn` cannot be `async`", f.name.span, "C functions run to completion"));
            }
        }
        if f.is_async {
            self.uses_async = true;
            if f.ret_ref.is_some() {
                self.err(Diagnostic::new("E0705", "an async function cannot return a view", f.name.span, "the task outlives the call that started it"));
            }
            if f.attrs.iter().any(|a| a.name == "blocking") {
                self.err(Diagnostic::new("E0703", "an async function cannot be `@blocking`", f.name.span, "waiting would stop every other task"));
            }
        }
        id
    }

    /// `extern struct`: C lays it out, so its fields are what C can hold by value (fixed arrays
    /// of those included), and it is a plain value that C may copy.
    fn check_extern_struct(&mut self, sid: usize) {
        let decl = self.structs[sid].decl;
        if !decl.generics.is_empty() {
            self.err(Diagnostic::new("E0605", "an `extern struct` cannot be generic", decl.name.span, "C lays out one struct with one set of fields"));
        }
        if decl.fields.is_empty() {
            self.err(Diagnostic::new("E0605", "an `extern struct` needs at least one field", decl.name.span, "C has no empty structs"));
        }
        for m in &decl.methods {
            if m.name.name == "drop" || m.name.name == "copy" {
                self.err(Diagnostic::new("E0605", format!("an `extern struct` cannot have `{}`", m.name.name), m.name.span, "C copies it byte for byte, so it is a plain value"));
            }
        }
        let fields: Vec<(Ty, Span)> = self.structs[sid].fields.iter().map(|f| (f.ty.clone(), f.ty_span)).collect();
        for (t, span) in fields {
            let mut inner = &t;
            while let Ty::Array(e, n) = inner {
                if *n == 0 {
                    self.err(Diagnostic::new("E0605", "an `extern struct` cannot hold an empty array", span, "C has no arrays of no elements"));
                }
                inner = e;
            }
            let inner = inner.clone();
            self.c_type_check(&inner, span, "an `extern struct`", "hold");
        }
    }

    /// `@export` or `@export("symbol")` on a function: C calls it by that symbol, so it must
    /// have one C signature (SPEC.md section 14). Its parameters and result are checked with
    /// its body.
    fn check_export(&mut self, f: &ast::FnDecl, a: &ast::Attr, method: bool, id: usize) {
        let symbol = match (&a.arg, a.args.as_deref()) {
            (None, _) => f.name.name.clone(),
            (Some(_), Some([ast::AttrArg { name: None, value: ast::AttrValue::Str(s, true), .. }])) => s.clone(),
            _ => {
                self.err(Diagnostic::new("E0006", "`@export` takes the C symbol as a string, if anything", a.span, "write `@export` or `@export(\"symbol\")`"));
                return;
            }
        };
        let valid = symbol.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && symbol.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let why = if !valid {
            Some(format!("`{}` is not a C identifier", symbol))
        } else if symbol == "main" || symbol.starts_with("uni_") || symbol.starts_with("fn_") {
            Some(format!("`{}` is reserved: `main` and names starting with `uni_` or `fn_` belong to the generated C", symbol))
        } else if method {
            Some("`@export` is for a function declared at the top level of a file".to_string())
        } else if f.is_extern {
            Some("an `extern fn` is a C function already".to_string())
        } else {
            None
        };
        if let Some(why) = why {
            self.err(Diagnostic::new("E0006", format!("this function cannot be exported as `{}`", symbol), a.span, why));
            return;
        }
        if !f.generics.is_empty() {
            self.err(Diagnostic::new("E0605", "an `@export fn` cannot be generic", f.name.span, "C calls one function with one signature"));
        }
        if f.is_async {
            self.err(Diagnostic::new("E0605", "an `@export fn` cannot be `async`", f.name.span, "C calls it and waits for it to return"));
        }
        if f.ret_ref.is_some() {
            self.err(Diagnostic::new("E0605", "an `@export fn` cannot return a view", f.name.span, "C would keep a pointer that nothing keeps valid"));
        }
        if let Some(prev) = self.fns.iter().find(|g| g.export.as_deref() == Some(symbol.as_str())).map(|g| g.span) {
            self.err(Diagnostic::new("E0112", format!("two functions are exported as `{}`", symbol), a.span, "exported again here").related(prev, "first exported here"));
            return;
        }
        self.fns[id].export = Some(symbol);
    }

    fn resolve_fields(&mut self) {
        for sid in 0..self.structs.len() {
            let decl = self.structs[sid].decl;
            self.enter(self.module_at(decl.name.span));
            self.generic_scope = self.scope_of(&self.structs[sid].tparams.clone());
            let mut fields = vec![];
            let mut seen: HashMap<String, Span> = HashMap::new();
            for f in &decl.fields {
                if let Some(prev) = seen.get(&f.name.name) {
                    let prev = *prev;
                    self.err(
                        Diagnostic::new("E0112", format!("field `{}` is declared twice", f.name.name), f.name.span, "declared again here")
                            .related(prev, "first declared here"),
                    );
                    continue;
                }
                seen.insert(f.name.name.clone(), f.name.span);
                let ty = self.resolve_type(&f.ty);
                fields.push(FieldInfo { name: f.name.name.clone(), span: f.name.span, ty, ty_span: f.ty.span(), default: f.default.as_ref() });
            }
            self.structs[sid].fields = fields;
            if decl.is_extern {
                self.check_extern_struct(sid);
            }
            for m in &decl.methods {
                let tname = decl.name.name.clone();
                self.check_special_method(m, &tname, &decl.methods);
                let fid = self.push_fn(m, Some((Ty::Struct(sid), tname)));
                // A type may have several `from` functions, told apart by what they take.
                let again = self.structs[sid].methods.contains_key(&m.name.name);
                if m.name.name == "from" {
                    self.add_from((true, sid), fid);
                }
                // A field may share a method's name: `x.count` is the field, `x.count()` the method.
                if again && m.name.name != "from" {
                    self.err(Diagnostic::new("E0112", format!("`{}` is declared twice in `{}`", m.name.name, decl.name.name), m.name.span, "declared again here"));
                }
                if !(again && m.name.name == "from") {
                    self.structs[sid].methods.insert(m.name.name.clone(), fid);
                }
            }
        }
        self.generic_scope.clear();
        for eid in 0..self.enums.len() {
            if self.enums[eid].template.as_ref().map(|(t, _)| *t != eid).unwrap_or(false) {
                continue;
            }
            let decl = self.enums[eid].decl;
            self.enter(self.module_at(decl.name.span));
            self.generic_scope = self.scope_of(&self.enums[eid].tparams.clone());
            let mut variants = vec![];
            let mut seen: HashSet<String> = HashSet::new();
            for v in &decl.variants {
                if !seen.insert(v.name.name.clone()) {
                    self.err(Diagnostic::new("E0112", format!("variant `{}` is declared twice", v.name.name), v.name.span, "declared again here"));
                    continue;
                }
                let mut fields = vec![];
                for f in &v.fields {
                    let ty = self.resolve_type(&f.ty);
                    if f.default.is_some() {
                        self.err(unsupported("default values for variant fields", f.name.span));
                    }
                    fields.push(FieldInfo { name: f.name.name.clone(), span: f.name.span, ty, ty_span: f.ty.span(), default: None });
                }
                variants.push(VariantInfo { name: v.name.name.clone(), span: v.name.span, fields });
            }
            if variants.is_empty() {
                self.err(Diagnostic::new("E0113", format!("`{}` has no variants", decl.name.name), decl.name.span, "an enum needs at least one variant"));
            }
            self.enums[eid].variants = variants;
            for m in &decl.methods {
                let tname = decl.name.name.clone();
                self.check_special_method(m, &tname, &decl.methods);
                let fid = self.push_fn(m, Some((Ty::Enum(eid), tname)));
                // `Color.Hex` must name one thing, a variant or a constructor.
                if let Some(v) = self.enums[eid].variants.iter().find(|v| v.name == m.name.name) {
                    let at = v.span;
                    self.err(
                        Diagnostic::new("E0112", format!("`{}` is both a variant and a function of `{}`", m.name.name, decl.name.name), m.name.span, "the function is declared here")
                            .related(at, "the variant is declared here"),
                    );
                }
                if m.name.name == "from" {
                    self.add_from((false, eid), fid);
                    if self.enums[eid].methods.contains_key("from") {
                        continue;
                    }
                }
                self.enums[eid].methods.insert(m.name.name.clone(), fid);
            }
        }
    }

    /// `drop` runs when a value's owner ends, so it takes the value as `mut self` and nothing
    /// else, gives nothing back and cannot wait or fail. A type with `drop` that can be copied
    /// says how with `fn copy(self): T`.
    fn check_special_method(&mut self, m: &ast::FnDecl, tname: &str, siblings: &[ast::FnDecl]) {
        let name = m.name.name.as_str();
        if name != "drop" && name != "copy" {
            return;
        }
        let self_mode = m.params.first().filter(|p| p.is_self).map(|p| p.mode);
        let problem = if name == "drop" {
            if m.is_async {
                Some("it cannot be `async`: it runs where the value's owner ends, without waiting")
            } else if m.attrs.iter().any(|a| a.name == "blocking") {
                Some("it cannot be `@blocking`: it may run in async code, where waiting would stop every task")
            } else if !m.generics.is_empty() {
                Some("it takes no type parameters")
            } else if self_mode != Some(ParamMode::Mut) {
                Some("it takes the value as `mut self`")
            } else if m.params.len() > 1 {
                Some("it takes no other parameters")
            } else if m.ret.is_some() {
                Some("it returns nothing and cannot fail")
            } else {
                None
            }
        } else {
            // Only checked for types with `drop`, where the copy is called for them.
            let has_drop = siblings.iter().any(|d| d.name.name == "drop");
            let returns_self = matches!(&m.ret, Some(ast::TypeExpr::Named { name: n, .. }) if n.name == tname);
            if !has_drop {
                None
            } else if m.is_async || !m.generics.is_empty() || self_mode != Some(ParamMode::Read) || m.params.len() > 1 || !returns_self {
                Some("a type with `drop` is copied by `fn copy(self)` returning a new value of the type")
            } else {
                None
            }
        };
        if let Some(why) = problem {
            let shape = if name == "drop" { "fn drop(mut self)".to_string() } else { format!("fn copy(self): {}", tname) };
            self.err(Diagnostic::new("E0141", format!("`{}` of `{}` must be `{}`", name, tname, shape), m.name.span, why));
        }
    }

    /// Records a `from` function; each after the first gets a C name of its own.
    fn add_from(&mut self, key: (bool, usize), fid: usize) {
        let list = self.froms.entry(key).or_default();
        if !list.is_empty() {
            let n = list.len() + 1;
            self.fns[fid].c_name = format!("{}_{}", self.fns[fid].c_name, n);
        }
        list.push(fid);
    }

    /// A type with several `from` functions: each takes one value and no `self`, and no two
    /// take the same type, so a call or a `?` can tell which one is meant.
    fn check_froms(&mut self) {
        let mut keys: Vec<(bool, usize)> = self.froms.keys().copied().collect();
        keys.sort();
        for key in keys {
            let list = self.froms[&key].clone();
            if list.len() < 2 {
                continue;
            }
            let tname = if key.0 { self.structs[key.1].name.clone() } else { self.enums[key.1].name.clone() };
            let own = if key.0 { self.structs[key.1].tparams.len() } else { self.enums[key.1].tparams.len() };
            let mut seen: Vec<(Ty, Span)> = vec![];
            for f in list {
                let info = &self.fns[f];
                let span = info.span;
                if info.params.len() != 1 || info.params[0].is_self || info.tparams.len() != own {
                    self.err(Diagnostic::new(
                        "E0112",
                        format!("`{}` has several `from` functions, so each must take one value", tname),
                        span,
                        "this one takes `self`, type parameters or a number of values other than one",
                    ));
                    continue;
                }
                let t = info.params[0].ty.clone();
                if let Some((_, prev)) = seen.iter().find(|(p, _)| *p == t) {
                    let prev = *prev;
                    let shown = self.show(&t);
                    self.err(
                        Diagnostic::new("E0112", format!("`{}` has two `from` functions that take `{}`", tname, shown), span, "declared again here")
                            .related(prev, "first declared here"),
                    );
                    continue;
                }
                seen.push((t, span));
            }
        }
    }

    /// Which of several `from` functions a call `Type.from(value)` means: the one taking the
    /// value's type, or else the only one the value converts to. Reports E0145 when none or
    /// several fit.
    fn pick_from(&mut self, list: &[usize], tname: &str, owner: &Ty, args: &[ast::Arg]) -> Option<usize> {
        let [arg] = args else { return Some(list[0]) };
        if arg.name.is_some() || matches!(arg.value.kind, ast::ExprKind::Closure { .. } | ast::ExprKind::AsyncClosure(_)) {
            return Some(list[0]);
        }
        let sub = self.owner_subst(owner);
        let mut params = vec![];
        for &f in list {
            let pt = self.fns[f].params.first().map(|p| p.ty.clone()).unwrap_or(Ty::Poison);
            params.push((f, self.subst(&pt, &sub)));
        }
        // Looked at for its type only: the call checks it again, which reports any error once.
        let before = self.diags.len();
        let v = self.expr(&arg.value, None);
        self.diags.truncate(before);
        if v.ty.is_poison() {
            return Some(list[0]);
        }
        if let Some((f, _)) = params.iter().find(|(_, t)| *t == v.ty) {
            return Some(*f);
        }
        let mut fits = vec![];
        for (f, t) in &params {
            let before = self.diags.len();
            let x = self.expr_as(&arg.value, t);
            if self.diags.len() == before && !x.ty.is_poison() {
                fits.push((*f, t.clone()));
            }
            self.diags.truncate(before);
        }
        if fits.len() == 1 {
            return Some(fits[0].0);
        }
        let shown = self.show(&v.ty);
        let d = if fits.is_empty() {
            let takes: Vec<String> = params.iter().map(|(_, t)| format!("`{}`", self.show(t))).collect();
            Diagnostic::new("E0145", format!("no `from` of `{}` takes `{}`", tname, shown), arg.value.span, format!("its `from` functions take {}", join_or(&takes)))
        } else {
            let takes: Vec<String> = fits.iter().map(|(_, t)| format!("`{}`", self.show(t))).collect();
            Diagnostic::new("E0145", format!("`{}.from` could take this value as {}", tname, join_or(&takes)), arg.value.span, format!("say which with `as`, as in `{} as {}`", self.text(arg.value.span), self.show(&fits[0].1)))
        };
        self.err(d.related(self.fns[list[0]].span, "`from` declared here"));
        for a in args {
            self.expr(&a.value, None);
        }
        None
    }

    fn compute_owned(&mut self) {
        self.fields_resolved = true;
        for id in 0..self.structs.len() {
            self.fill_instance(id, None);
        }
        for id in 0..self.enums.len() {
            self.fill_enum_instance(id, None);
        }
        // A type with `drop` owns what it stands for, whatever its fields are.
        for s in &mut self.structs {
            s.owned |= s.methods.contains_key("drop");
        }
        for e in &mut self.enums {
            e.owned |= e.methods.contains_key("drop");
        }
        loop {
            let mut changed = false;
            for sid in 0..self.structs.len() {
                if !self.structs[sid].owned && self.structs[sid].fields.iter().any(|f| self.is_owned(&f.ty)) {
                    self.structs[sid].owned = true;
                    changed = true;
                }
            }
            for eid in 0..self.enums.len() {
                if !self.enums[eid].owned && self.enums[eid].variants.iter().any(|v| v.fields.iter().any(|f| self.is_owned(&f.ty))) {
                    self.enums[eid].owned = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// A struct that contains itself by value has no size.
    fn check_recursive_types(&mut self) {
        fn contains(c: &Checker, t: &Ty, target: &Ty, seen: &mut HashSet<Ty>) -> bool {
            if t == target {
                return true;
            }
            if !seen.insert(t.clone()) {
                return false;
            }
            match t {
                Ty::Option(e) | Ty::Array(e, _) => contains(c, e, target, seen),
                Ty::Result(a, b) => contains(c, a, target, seen) || contains(c, b, target, seen),
                Ty::Tuple(ts) => ts.iter().any(|t| contains(c, t, target, seen)),
                Ty::Struct(id) => c.structs[*id].fields.iter().any(|f| contains(c, &f.ty, target, seen)),
                Ty::Enum(id) => c.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| contains(c, &f.ty, target, seen))),
                _ => false,
            }
        }
        for sid in 0..self.structs.len() {
            let target = Ty::Struct(sid);
            for fi in 0..self.structs[sid].fields.len() {
                let fty = self.structs[sid].fields[fi].ty.clone();
                if contains(self, &fty, &target, &mut HashSet::new()) {
                    let f = &self.structs[sid].fields[fi];
                    let span = f.ty_span;
                    let ty_text = self.text(span);
                    let name = self.structs[sid].name.clone();
                    self.err(
                        Diagnostic::new("E0119", format!("`{}` contains itself, so it has no fixed size", name), span, "stored inline here")
                            .suggestion(format!("store it on the heap: change `{}` to `Box<{}>`", ty_text, ty_text), vec![edit(span, format!("Box<{}>", ty_text))]),
                    );
                }
            }
        }
        for eid in 0..self.enums.len() {
            let target = Ty::Enum(eid);
            for vi in 0..self.enums[eid].variants.len() {
                for fi in 0..self.enums[eid].variants[vi].fields.len() {
                    let fty = self.enums[eid].variants[vi].fields[fi].ty.clone();
                    if contains(self, &fty, &target, &mut HashSet::new()) {
                        let span = self.enums[eid].variants[vi].fields[fi].ty_span;
                        let ty_text = self.text(span);
                        let name = self.enums[eid].name.clone();
                        self.err(
                            Diagnostic::new("E0119", format!("`{}` contains itself, so it has no fixed size", name), span, "stored inline here")
                                .suggestion(format!("store it on the heap: change `{}` to `Box<{}>`", ty_text, ty_text), vec![edit(span, format!("Box<{}>", ty_text))]),
                        );
                    }
                }
            }
        }
    }

    fn resolve_signatures(&mut self) {
        for fid in 0..self.fns.len() {
            let Some(decl) = self.fns[fid].decl else { continue };
            self.enter(self.module_at(decl.span));
            let owner = self.fns[fid].owner.clone();
            self.generic_scope = self.scope_of(&self.fns[fid].tparams.clone());
            let mut params = vec![];
            let mut seen: HashMap<String, Span> = HashMap::new();
            for (i, p) in decl.params.iter().enumerate() {
                let ty = if p.is_self {
                    match &owner {
                        Some(t) if i == 0 => t.clone(),
                        Some(_) => {
                            self.err(Diagnostic::new("E0001", "`self` must be the first parameter", p.name.span, "move `self` to the front"));
                            Ty::Poison
                        }
                        None => {
                            self.err(Diagnostic::new("E0114", "`self` is only allowed in methods", p.name.span, "this function is not inside a `struct` or `enum`"));
                            Ty::Poison
                        }
                    }
                } else {
                    self.resolve_type(p.ty.as_ref().unwrap())
                };
                if let Some(prev) = seen.get(&p.name.name) {
                    let prev = *prev;
                    self.err(
                        Diagnostic::new("E0112", format!("parameter `{}` is declared twice", p.name.name), p.name.span, "declared again here")
                            .related(prev, "first declared here"),
                    );
                }
                seen.insert(p.name.name.clone(), p.name.span);
                let copied = if decl.is_async && p.mode == ParamMode::Read { self.task_copy(&ty) } else { None };
                params.push(ParamInfo {
                    name: p.name.name.clone(),
                    mode: p.mode,
                    ty,
                    span: p.span,
                    name_span: p.name.span,
                    default: p.default.as_ref(),
                    is_self: p.is_self,
                    copied,
                });
            }
            let ret = match &decl.ret {
                Some(_) if decl.ret_mut => Ty::Poison,
                Some(t) => self.resolve_type(t),
                None => Ty::Void,
            };
            self.generic_scope.clear();
            self.fns[fid].params = params;
            self.fns[fid].ret = ret;
        }
    }

    fn check_field_views(&mut self) {
        let mut problems = vec![];
        for s in self.structs.iter().filter(|s| s.template.as_ref().map(|(_, a)| a.iter().all(|t| matches!(t, Ty::Param(_)))).unwrap_or(true)) {
            for f in &s.fields {
                if is_view_type(&f.ty) {
                    problems.push((f.ty.clone(), f.ty_span));
                }
            }
        }
        for e in &self.enums {
            for v in &e.variants {
                for f in &v.fields {
                    if is_view_type(&f.ty) {
                        problems.push((f.ty.clone(), f.ty_span));
                    }
                }
            }
        }
        for (ty, span) in problems {
            let shown = self.show(&ty);
            let owned = self.owned_version(&ty);
            let owned_text = self.show(&owned);
            let line = self.line_of(span);
            let (label, what) = match &ty {
                Ty::Str => (format!("`str` refers to text owned elsewhere, so it cannot be stored"), "own the text"),
                Ty::Slice(_) => (format!("`{}` refers to values owned elsewhere, so it cannot be stored", shown), "own the values"),
                _ => (format!("`{}` contains a view, so it cannot be stored", shown), "own the data"),
            };
            self.err(
                Diagnostic::new("E0302", format!("a field cannot hold the view type `{}`", shown), span, label).suggestion(
                    format!("{}: change `{}` to `{}` on line {}", what, shown, owned_text, line),
                    vec![edit(span, owned_text)],
                ),
            );
        }
    }

    /// What an async function keeps of a read-only argument of type `t`: a copy of text, of a
    /// slice of values that are not views, or of an owned value. `None` when nothing is needed
    /// (plain values) or possible.
    fn task_copy(&self, t: &Ty) -> Option<Ty> {
        match t {
            Ty::Str => Some(Ty::String),
            // A handle is copied, not what it points at.
            Ty::Shared(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) => Some(t.clone()),
            Ty::Slice(e) if !is_view_type(e) && !self.uncopyable(e) => Some(Ty::List(e.clone())),
            t if self.is_owned(t) && !is_view_type(t) && !self.uncopyable(t) && !matches!(t, Ty::Param(_) | Ty::Any(_)) => Some(t.clone()),
            _ => None,
        }
    }

    /// What a task started by an async closure keeps of a value: as for an async function,
    /// and a type parameter's value as a copy of it.
    fn closure_task_copy(&self, t: &Ty) -> Option<Ty> {
        match t {
            Ty::Param(_) => Some(t.clone()),
            _ => self.task_copy(t),
        }
    }

    fn owned_version(&self, t: &Ty) -> Ty {
        match t {
            Ty::Str => Ty::String,
            Ty::Slice(e) => Ty::List(Box::new(self.owned_version(e))),
            Ty::Array(e, n) => Ty::Array(Box::new(self.owned_version(e)), *n),
            Ty::List(e) => Ty::List(Box::new(self.owned_version(e))),
            Ty::Boxed(e) => Ty::Boxed(Box::new(self.owned_version(e))),
            Ty::Option(e) => Ty::Option(Box::new(self.owned_version(e))),
            Ty::Result(a, b) => Ty::Result(Box::new(self.owned_version(a)), Box::new(self.owned_version(b))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.owned_version(t)).collect()),
            Ty::Map(k, v) => Ty::Map(Box::new(self.owned_version(k)), Box::new(self.owned_version(v))),
            Ty::Set(e) => Ty::Set(Box::new(self.owned_version(e))),
            other => other.clone(),
        }
    }

    pub fn resolve_type(&mut self, t: &ast::TypeExpr) -> Ty {
        match t {
            ast::TypeExpr::Void(_) => Ty::Void,
            ast::TypeExpr::Optional(inner, span) => {
                let t = self.resolve_type(inner);
                if t == Ty::Void {
                    // `void?` was a C struct with a `void` field, which the C compiler refused.
                    self.err(Diagnostic::new("E0104", "`void` cannot be optional: it has no value to be there or not", *span, "a `bool` says whether something happened"));
                    return Ty::Poison;
                }
                Ty::Option(Box::new(t))
            }
            ast::TypeExpr::Ptr(inner, _) => match &**inner {
                ast::TypeExpr::Qualified(m, n, a, s) if self.c_aliases.contains_key(&m.name) && a.is_empty() => Ty::Ptr(Box::new(self.c_type_name(m, n, *s, true))),
                _ => Ty::Ptr(Box::new(self.resolve_type(inner))),
            },
            ast::TypeExpr::Qualified(m, n, a, s) => self.qualified_type(m, n, a, *s),
            ast::TypeExpr::Slice(inner, _) => Ty::Slice(Box::new(self.resolve_type(inner))),
            ast::TypeExpr::Tuple(items, _) => Ty::Tuple(items.iter().map(|t| self.resolve_type(t)).collect()),
            ast::TypeExpr::Array(inner, n, _) => {
                let elem = self.resolve_type(inner);
                match &n.kind {
                    ast::ExprKind::Int(text) => match parse_int_literal(text) {
                        Some(v) => Ty::Array(Box::new(elem), v as u64),
                        None => Ty::Poison,
                    },
                    _ => {
                        self.err(unsupported("array sizes that are not integer literals", n.span));
                        Ty::Poison
                    }
                }
            }
            ast::TypeExpr::Fn(params, ret, span, modes) => {
                if params.len() > Modes::MAX && modes.iter().any(|m| *m != ParamMode::Read) {
                    self.err(Diagnostic::new("E0001", format!("a `fn` type with `mut` or `own` parameters takes at most {} of them", Modes::MAX), *span, "too many parameters"));
                }
                let ps = params.iter().map(|t| self.resolve_type(t)).collect();
                let r = match ret {
                    Some(r) => self.resolve_type(r),
                    None => Ty::Void,
                };
                fn_ty(ps, r, Modes::of(modes.iter().copied()))
            }
            ast::TypeExpr::CFn(params, ret, _) => {
                let mut ps = vec![];
                for p in params {
                    let t = self.resolve_type(p);
                    self.c_type_check(&t, p.span(), "a C function pointer", "take");
                    ps.push(t);
                }
                let r = match ret {
                    Some(r) => {
                        let t = self.resolve_type(r);
                        self.c_type_check(&t, r.span(), "a C function pointer", "return");
                        t
                    }
                    None => Ty::Void,
                };
                Ty::CFn(ps, Box::new(r))
            }
            ast::TypeExpr::Handle { weak, mutable, inner, span } => {
                let t = self.resolve_type(inner);
                if is_view_type(&t) {
                    let shown = self.show(&t);
                    self.err(Diagnostic::new("E0302", format!("a `shared` value cannot hold the view type `{}`", shown), *span, "a view cannot be kept"));
                }
                if *weak {
                    Ty::Weak(Box::new(t), *mutable)
                } else {
                    Ty::Shared(Box::new(t), *mutable)
                }
            }
            ast::TypeExpr::Any(name, span) => {
                self.err(Diagnostic::new("E0133", format!("`any {}` must be held in a `Box`", name.name), *span, format!("write `Box<any {}>`", name.name)));
                Ty::Poison
            }
            ast::TypeExpr::Named { name, args, span } => {
                let n = name.name.as_str();
                if let Some(&p) = self.generic_scope.get(n) {
                    self.add_ref(Sym::TParam(p), name.span);
                    return Ty::Param(p);
                }
                if let Some(t) = self.alias_args.get(n) {
                    return t.clone();
                }
                if let Some(Sym::Alias(i)) = self.globals.get(n).copied() {
                    self.add_ref(Sym::Alias(i), name.span);
                    return self.alias_type(i, args, *span);
                }
                if self.index.is_some() && !self.globals.contains_key(n) {
                    self.index_builtin(format!("type {}", n), name.span);
                }
                let arity = |c: &mut Self, want: usize| -> bool {
                    if args.len() != want {
                        c.err(Diagnostic::new(
                            "E0115",
                            format!("`{}` takes {} type argument{}, found {}", n, want, if want == 1 { "" } else { "s" }, args.len()),
                            *span,
                            "wrong number of type arguments",
                        ));
                        false
                    } else {
                        true
                    }
                };
                if let Some(k) = IntKind::from_name(n) {
                    if !args.is_empty() {
                        arity(self, 0);
                    }
                    return Ty::Int(k);
                }
                let simple = match n {
                    "f32" => Some(Ty::F32),
                    "f64" => Some(Ty::F64),
                    "bool" => Some(Ty::Bool),
                    "char" => Some(Ty::Char),
                    "str" => Some(Ty::Str),
                    "String" => Some(Ty::String),
                    "Error" => Some(Ty::Error),
                    _ => None,
                };
                if let Some(t) = simple {
                    if !args.is_empty() {
                        arity(self, 0);
                    }
                    return t;
                }
                match n {
                    "List" | "Box" => {
                        if !arity(self, 1) {
                            return Ty::Poison;
                        }
                        if n == "Box" {
                            if let ast::TypeExpr::Any(iname, ispan) = &args[0] {
                                if let Some((m, n)) = iname.name.split_once('.') {
                                    let mi = ast::Ident { name: m.to_string(), span: iname.span };
                                    let ni = ast::Ident { name: n.to_string(), span: iname.span };
                                    return match self.qualified_iface(&mi, &ni) {
                                        Some(i) => Ty::Boxed(Box::new(Ty::Any(i))),
                                        None => Ty::Poison,
                                    };
                                }
                                return match self.globals.get(&iname.name).copied() {
                                    Some(Sym::Iface(i)) => {
                                        self.add_ref(Sym::Iface(i), iname.span);
                                        Ty::Boxed(Box::new(Ty::Any(i)))
                                    }
                                    _ => {
                                        self.err(Diagnostic::new("E0111", format!("unknown interface `{}`", iname.name), *ispan, "`any` needs an interface"));
                                        Ty::Poison
                                    }
                                };
                            }
                        }
                        let e = self.resolve_type(&args[0]);
                        return if n == "List" { Ty::List(Box::new(e)) } else { Ty::Boxed(Box::new(e)) };
                    }
                    "Result" => {
                        if args.len() == 1 {
                            return Ty::Result(Box::new(self.resolve_type(&args[0])), Box::new(Ty::Error));
                        }
                        if !arity(self, 2) {
                            return Ty::Poison;
                        }
                        let v = self.resolve_type(&args[0]);
                        let e = self.resolve_type(&args[1]);
                        return Ty::Result(Box::new(v), Box::new(e));
                    }
                    "Arena" => {
                        arity(self, 0);
                        return Ty::Arena;
                    }
                    "Task" => {
                        if !arity(self, 1) {
                            return Ty::Poison;
                        }
                        return Ty::Task(Box::new(self.resolve_type(&args[0])));
                    }
                    // `RwLock` and `Atomic` came after the prelude was fixed: a program's own
                    // type of that name hides them (docs/stability.md).
                    "Mutex" | "Channel" | "RwLock" | "Atomic" if !matches!(n, "RwLock" | "Atomic") || !self.globals.contains_key(n) => {
                        if !arity(self, 1) {
                            return Ty::Poison;
                        }
                        let inner = Box::new(self.resolve_type(&args[0]));
                        return match name.name.as_str() {
                            "Mutex" => Ty::Mutex(inner),
                            "RwLock" => Ty::RwLock(inner),
                            "Atomic" => {
                                let t = Ty::Atomic(inner);
                                self.check_sync_inner(&t, args[0].span());
                                t
                            }
                            _ => Ty::Channel(inner),
                        };
                    }
                    "Map" => {
                        if !arity(self, 2) {
                            return Ty::Poison;
                        }
                        let k = self.resolve_type(&args[0]);
                        let v = self.resolve_type(&args[1]);
                        self.check_key(&k, args[0].span(), "a map key");
                        return Ty::Map(Box::new(k), Box::new(v));
                    }
                    "Set" => {
                        if !arity(self, 1) {
                            return Ty::Poison;
                        }
                        let e = self.resolve_type(&args[0]);
                        self.check_key(&e, args[0].span(), "a set element");
                        return Ty::Set(Box::new(e));
                    }
                    _ => {}
                }
                match self.globals.get(n).copied() {
                    Some(Sym::Struct(id)) => {
                        self.add_ref(Sym::Struct(id), name.span);
                        let want = self.structs[id].tparams.len();
                        if want == 0 {
                            if !args.is_empty() {
                                arity(self, 0);
                            }
                            return Ty::Struct(id);
                        }
                        if !arity(self, want) {
                            return Ty::Poison;
                        }
                        let targs: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
                        if targs.iter().any(|t| t.is_poison()) {
                            return Ty::Poison;
                        }
                        Ty::Struct(self.instance(id, targs, *span))
                    }
                    Some(Sym::Enum(id)) => {
                        self.add_ref(Sym::Enum(id), name.span);
                        let want = self.enums[id].tparams.len();
                        if want == 0 {
                            if !args.is_empty() {
                                arity(self, 0);
                            }
                            return Ty::Enum(id);
                        }
                        if !arity(self, want) {
                            return Ty::Poison;
                        }
                        let targs: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
                        if targs.iter().any(|t| t.is_poison()) {
                            return Ty::Poison;
                        }
                        Ty::Enum(self.enum_instance(id, targs, *span))
                    }
                    Some(Sym::Iface(i)) => {
                        self.err(Diagnostic::new(
                            "E0133",
                            format!("`{}` is an interface, not a type", n),
                            name.span,
                            format!("use `Box<any {}>`, or a type parameter `T: {}`", n, n),
                        ));
                        let _ = i;
                        Ty::Poison
                    }
                    _ if crate::targets::dropped(n).is_some() => {
                        let systems = crate::targets::dropped(n).map(|d| d.1).unwrap_or_default();
                        let d = Diagnostic::new("E0111", format!("`{}` is declared only for {}", n, systems), name.span, "used here");
                        self.err(crate::targets::explain(d, n));
                        Ty::Poison
                    }
                    _ => {
                        // A type by the name it has in another language: its name here, not a
                        // standard module's function of that name (`random.int` for `int`).
                        if let Some(ours) = foreign_type(n) {
                            let line = self.line_of(name.span);
                            let label = if ours == "?" { "an optional type is the type with `?` after it, as `i64?`".to_string() } else { format!("this is `{}` in Uni", ours) };
                            let mut d = Diagnostic::new("E0111", format!("unknown type `{}`", n), name.span, label);
                            if ours != "?" {
                                d = d.suggestion(format!("change `{}` to `{}` on line {}", n, ours, line), vec![edit(name.span, ours.to_string())]);
                            }
                            self.err(d);
                            return Ty::Poison;
                        }
                        let mut d = Diagnostic::new("E0111", format!("unknown type `{}`", n), name.span, "not declared");
                        let mut candidates: Vec<(String, Option<Span>)> =
                            ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str", "String", "List", "Box", "Result", "Error"]
                                .iter()
                                .map(|s| (s.to_string(), None))
                                .collect();
                        for (gname, sym) in &self.globals {
                            if matches!(sym, Sym::Struct(_) | Sym::Enum(_)) {
                                candidates.push((gname.clone(), Some(self.sym_span(*sym))));
                            }
                        }
                        if let Some((best, at)) = closest(n, &candidates) {
                            if let Some(at) = at {
                                d = d.related(at, "a similar type is declared here");
                            }
                            let line = self.line_of(name.span);
                            d = d.suggestion(format!("change `{}` to `{}` on line {}", n, best, line), vec![edit(name.span, best.clone())]);
                        }
                        d = self.std_import_fixes(d, n, name.span);
                        self.err(d);
                        Ty::Poison
                    }
                }
            }
        }
    }

    // ---------- naming ----------

    fn naming_error(&mut self, kind: &str, rule: &str, name: &str, decl: Span, uses: Vec<Span>, fixed: String) {
        if fixed.is_empty() || fixed == name {
            return;
        }
        // A PascalCase static function that is not a constructor: the message says why.
        let message = match kind.strip_prefix("static function of ") {
            Some(owner) => format!("only a constructor, a static function that returns `{}`, may have a PascalCase name", owner),
            None => format!("{} names use `{}`", kind, rule),
        };
        let mut spans = vec![decl];
        for u in uses {
            if u != decl && !spans.contains(&u) {
                spans.push(u);
            }
        }
        spans.sort_by_key(|s| s.lo);
        let n = spans.len();
        let edits = spans.iter().map(|s| edit(*s, fixed.clone())).collect();
        self.err(
            Diagnostic::new("E0003", message, decl, format!("found `{}`", name)).fix(
                format!("rename `{}` to `{}` ({} place{})", name, fixed, n, if n == 1 { "" } else { "s" }),
                edits,
            ),
        );
    }

    fn check_naming(&mut self) {
        let mut todo: Vec<(String, String, String, Span, Vec<Span>, String)> = vec![];
        let get = |c: &Self, s: Sym| c.refs.get(&s).cloned().unwrap_or_default();
        // What `objc.rs` writes, and the methods of Objective-C classes, which are named as
        // Objective-C names them (`keyDown`, `hasMarkedText`).
        let generated = |c: &Self, at: Span| !c.generated_files.is_empty() && c.generated_files.contains(&c.src.file_index(at.lo));
        let objc_method = |c: &Self, owner: &Option<Ty>| matches!(owner, Some(Ty::Struct(id)) if c.structs[*id].name.starts_with("ObjcFields_"));
        for (i, f) in self.fns.iter().enumerate() {
            if f.test_name.is_some() || generated(self, f.span) || objc_method(self, &f.owner) {
                continue;
            }
            if !is_snake(&f.name) {
                // A constructor may be named like a variant (SPEC.md section 9.2).
                let static_fn = f.owner.is_some() && !f.params.first().is_some_and(|p| p.is_self);
                if static_fn && is_pascal(&f.name) && self.is_constructor(i) {
                    continue;
                }
                let kind = match &f.owner {
                    Some(o) if static_fn && is_pascal(&f.name) => format!("static function of {}", self.show(o)),
                    Some(_) => "method".into(),
                    None => "function".into(),
                };
                todo.push((kind, "snake_case".into(), f.name.clone(), f.span, get(self, Sym::Fn(i)), to_snake(&f.name)));
            }
        }
        for (i, s) in self.structs.iter().enumerate() {
            if generated(self, s.span) {
                continue;
            }
            if !is_pascal(&s.name) {
                todo.push(("type".into(), "PascalCase".into(), s.name.clone(), s.span, get(self, Sym::Struct(i)), to_pascal(&s.name)));
            }
            for (fi, f) in s.fields.iter().enumerate() {
                if !is_snake(&f.name) {
                    todo.push(("field".into(), "snake_case".into(), f.name.clone(), f.span, get(self, Sym::Field(i, fi)), to_snake(&f.name)));
                }
            }
        }
        for (i, e) in self.enums.iter().enumerate() {
            if e.template.as_ref().map(|(t, _)| *t != i).unwrap_or(false) {
                continue;
            }
            if !is_pascal(&e.name) {
                todo.push(("type".into(), "PascalCase".into(), e.name.clone(), e.span, get(self, Sym::Enum(i)), to_pascal(&e.name)));
            }
            for (vi, v) in e.variants.iter().enumerate() {
                if !is_pascal(&v.name) {
                    todo.push(("variant".into(), "PascalCase".into(), v.name.clone(), v.span, get(self, Sym::Variant(i, vi)), to_pascal(&v.name)));
                }
            }
        }
        for (i, c) in self.consts.iter().enumerate() {
            if !is_upper_snake(&c.name) {
                todo.push(("constant".into(), "UPPER_SNAKE_CASE".into(), c.name.clone(), c.span, get(self, Sym::Const(i)), to_upper_snake(&c.name)));
            }
        }
        for (kind, rule, name, decl, uses, fixed) in todo {
            self.naming_error(&kind, &rule, &name, decl, uses, fixed);
        }
    }

    // ---------- constants ----------

    fn check_const(&mut self, i: usize) {
        if self.consts[i].state != 0 {
            return;
        }
        let prev = self.enter(self.module_at(self.consts[i].span));
        self.check_const_in(i);
        self.enter(prev);
    }

    fn check_const_in(&mut self, i: usize) {
        self.consts[i].state = 1;
        let decl = self.consts[i].decl;
        let saved = std::mem::replace(&mut self.cur, Ctx::global());
        let ty = decl.ty.as_ref().map(|t| self.resolve_type(t));
        let value = match &ty {
            Some(t) => self.expr_as(&decl.value, t),
            None => self.expr(&decl.value, None),
        };
        self.cur = saved;
        if !is_const_expr(&value) {
            fn constant_type(t: &Ty) -> bool {
                match t {
                    Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Str | Ty::Poison => true,
                    Ty::Tuple(ts) => ts.iter().all(constant_type),
                    Ty::Array(e, _) => constant_type(e),
                    _ => false,
                }
            }
            let label = if constant_type(&value.ty) {
                "this value is computed when the program runs".to_string()
            } else {
                format!("this is {} `{}`; a constant is a number, `bool`, `char`, `str`, or a tuple or fixed array of these", article(&self.show(&value.ty)), self.show(&value.ty))
            };
            self.err(Diagnostic::new("E0120", "a top-level constant must be known at compile time", decl.value.span, label));
        }
        self.consts[i].value = Some(value);
        self.consts[i].state = 2;
    }

    // ---------- functions ----------

    fn new_local(&mut self, name: &str, ty: Ty, kind: LocalKind, mutable: bool, decl: Span, kw: Option<Span>) -> usize {
        // A local cannot shadow another visible local of the same function.
        if name != "_" {
            if let Some(prev) = self.lookup_local(name) {
                let prev_span = self.cur.locals[prev].decl;
                self.err(
                    Diagnostic::new("E0112", format!("`{}` is already declared in this function", name), decl, "declared again here")
                        .related(prev_span, "first declared here"),
                );
            }
            if !is_snake(name) {
                // Reported once per local, with every use, after the function is checked.
            }
        }
        // `_0` is a name, but `0_` is not one in C.
        let trimmed = name.trim_start_matches('_');
        let base = if trimmed.starts_with(|c: char| c.is_ascii_digit()) { format!("v{}_", trimmed) } else { format!("{}_", trimmed) };
        let c_name = unique_c_name(&mut self.cur, base.clone(), &base);
        let id = self.cur.locals.len();
        self.cur.locals.push(ir::Local { name: name.to_string(), ty, c_name, kind, mutable, by_ref: false, decl, kw, sources: vec![] });
        self.cur.local_refs.push(vec![]);
        let depth = self.cur.loops;
        self.cur.local_loops.push(depth);
        if name != "_" {
            self.cur.scopes.last_mut().unwrap().push(id);
            let depth = self.cur.scopes.len() - 1;
            self.cur.by_name.entry(name.to_string()).or_default().push((depth, id));
        }
        id
    }

    /// A local of this function, or of an enclosing one, which a closure then captures.
    fn resolve_local(&mut self, name: &str) -> Option<usize> {
        if let Some(id) = self.lookup_local(name) {
            return Some(id);
        }
        let n = self.outer.len();
        let mut found = None;
        for level in (0..n).rev() {
            if let Some(id) = lookup_in(&self.outer[level], name) {
                found = Some((level, id));
                break;
            }
        }
        let (level, mut id) = found?;
        for j in level + 1..=n {
            id = self.capture_in(j, id);
        }
        Some(id)
    }

    /// Makes local `parent` of context `j - 1` visible in context `j` (the closure).
    fn capture_in(&mut self, j: usize, parent: usize) -> usize {
        let n = self.outer.len();
        let p = if j - 1 == n { self.cur.locals[parent].clone() } else { self.outer[j - 1].locals[parent].clone() };
        let c = if j == n { &mut self.cur } else { &mut self.outer[j] };
        // A copy of one of its fields (`capture_path_in`) is not the variable.
        if let Some(&(_, own, _)) = c.captures.iter().find(|x| x.0 == parent && !c.path_caps.iter().any(|p| p.0 == x.1)) {
            return own;
        }
        let by_ref = !c.closure_owned;
        // A copy of a field (`item.id`) is named by its path.
        let base = format!("{}_", p.name.trim_start_matches('_').replace('.', "_"));
        let c_name = unique_c_name(c, base.clone(), &base);
        let id = c.locals.len();
        let sources = if by_ref { p.sources.clone() } else { vec![ViewSource::Owner(id)] };
        c.locals.push(ir::Local {
            name: p.name.clone(),
            ty: p.ty.clone(),
            c_name,
            kind: LocalKind::Capture(by_ref),
            mutable: by_ref && p.mutable,
            by_ref: false,
            decl: p.decl,
            kw: if by_ref { p.kw } else { None },
            sources,
        });
        c.local_refs.push(vec![]);
        c.local_loops.push(0);
        c.scopes[0].push(id);
        c.by_name.entry(c.locals[id].name.clone()).or_default().push((0, id));
        c.captures.push((parent, id, by_ref));
        id
    }

    fn lookup_local(&self, name: &str) -> Option<usize> {
        lookup_in(&self.cur, name)
    }

    /// `item.id` read in a closure that keeps what it captures, where `item` is a variable of
    /// an enclosing function and the field is a plain value: the closure captures a copy of the
    /// field, made when it is made, not the variable, which may be a view it could not keep
    /// (SPEC.md section 8.2). The path is struct fields only, each one visible here. `None`
    /// when this does not apply, and the field is then read as any other.
    fn captured_path(&mut self, base: &ast::Expr, name: &ast::Ident, span: Span) -> Option<ir::Expr> {
        if self.outer.is_empty() {
            return None;
        }
        let mut names = vec![name];
        let mut b = base;
        let root = loop {
            match &b.kind {
                ast::ExprKind::Field(inner, n) => {
                    names.push(n);
                    b = inner;
                }
                ast::ExprKind::Name(root) => break root,
                _ => return None,
            }
        };
        names.reverse();
        if self.lookup_local(&root.name).is_some() {
            return None;
        }
        let n = self.outer.len();
        let (level, id) = (0..n).rev().find_map(|level| lookup_in(&self.outer[level], &root.name).map(|id| (level, id)))?;
        let ctx = |c: &Self, j: usize| if j == n { (c.cur.closure_owned, c.cur.is_async) } else { (c.outer[j].closure_owned, c.outer[j].is_async) };
        if !(level + 1..=n).any(|j| ctx(self, j).0) || (level + 1..=n).any(|j| ctx(self, j).1) {
            return None;
        }
        let mut t = self.outer[level].locals[id].ty.clone();
        let mut steps = vec![];
        for n in &names {
            let Ty::Struct(sid) = t else { return None };
            let fi = self.structs[sid].fields.iter().position(|f| f.name == n.name)?;
            if !self.member_visible(self.structs[sid].fields[fi].span, self.field_public(sid, fi)) {
                return None;
            }
            steps.push((sid, fi));
            t = self.structs[sid].fields[fi].ty.clone();
        }
        if !is_plain_copy(&t, self) || t.is_poison() {
            return None;
        }
        for (n, &(sid, fi)) in names.iter().zip(&steps) {
            self.add_ref(Sym::Field(sid, fi), n.span);
        }
        let text = format!("{}.{}", root.name, names.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join("."));
        // Through each closure in turn: a borrowed one refers to what it uses, so the path
        // goes on from its capture of the variable; the first that keeps what it captures
        // keeps the copy, which those inside it then use.
        let mut cur = id;
        let mut rest = steps;
        for j in level + 1..=n {
            if ctx(self, j).0 && !rest.is_empty() {
                cur = self.capture_path_in(j, cur, std::mem::take(&mut rest), &text, t.clone());
            } else {
                cur = self.capture_in(j, cur);
            }
        }
        self.cur.local_refs[cur].push(span);
        let ty = self.cur.locals[cur].ty.clone();
        let mut e = self.mk(K::Local(cur), ty, root.span);
        for &(sid, fi) in &rest {
            let ft = self.structs[sid].fields[fi].ty.clone();
            e = self.mk(K::Field(Box::new(e), fi), ft, span);
        }
        e.span = span;
        Some(e)
    }

    /// A copy of the plain field at `steps` of local `parent` of context `j - 1`, captured by
    /// closure `j`, which keeps what it captures. One capture for each path, however often
    /// the closure reads it.
    fn capture_path_in(&mut self, j: usize, parent: usize, steps: Vec<(usize, usize)>, text: &str, ty: Ty) -> usize {
        let n = self.outer.len();
        let p = if j - 1 == n { self.cur.locals[parent].clone() } else { self.outer[j - 1].locals[parent].clone() };
        let c = if j == n { &mut self.cur } else { &mut self.outer[j] };
        if let Some(&(own, _, _)) = c.path_caps.iter().find(|x| x.1 == parent && x.2 == steps) {
            return own;
        }
        let base = format!("{}_", text.trim_start_matches('_').replace('.', "_"));
        let c_name = unique_c_name(c, base.clone(), &base);
        let id = c.locals.len();
        c.locals.push(ir::Local {
            name: text.to_string(),
            ty,
            c_name,
            kind: LocalKind::Capture(false),
            mutable: false,
            by_ref: false,
            decl: p.decl,
            kw: None,
            sources: vec![ViewSource::Owner(id)],
        });
        c.local_refs.push(vec![]);
        c.local_loops.push(0);
        c.captures.push((parent, id, false));
        c.path_caps.push((id, parent, steps));
        id
    }

    fn push_scope(&mut self) {
        self.cur.scopes.push(vec![]);
    }
    fn pop_scope(&mut self) {
        if let Some(gone) = self.cur.scopes.pop() {
            for id in gone {
                if let Some(ids) = self.cur.by_name.get_mut(&self.cur.locals[id].name) {
                    ids.retain(|&(_, x)| x != id);
                }
                self.unused_task_local(id);
            }
        }
    }

    fn check_fn(&mut self, fid: usize) {
        self.cur_fid = fid;
        self.enter(self.module_at(self.fns[fid].span));
        let info = &self.fns[fid];
        let ret = info.ret.clone();
        let ret_span = info.ret_span;
        let name = info.name.clone();
        let Some(body) = info.body else { return };
        let c_name = info.c_name.clone();
        self.closure_home = (c_name.clone(), 0);
        let test_name = info.test_name.clone();
        let (reorder, noinline, inline) = match info.decl {
            Some(d) => (
                d.attrs.iter().any(|a| a.name == "reorder"),
                d.attrs.iter().any(|a| a.name == "noinline"),
                d.attrs.iter().any(|a| a.name == "inline"),
            ),
            None => (false, false, false),
        };
        self.cur = Ctx { ret: ret.clone(), ret_span, fn_name: name.clone(), scope: body.span, ..Ctx::global() };
        let is_async = self.fns[fid].is_async;
        let is_extern = self.fns[fid].is_extern;
        self.cur.is_async = is_async;
        self.cur.unsafe_ok = self.fns[fid].is_unsafe;
        self.cur.in_test = test_name.is_some();
        // `drop` may run in async code, wherever a value ends, so it cannot wait either.
        self.cur.blocking = if is_async || (name == "drop" && self.fns[fid].owner.is_some()) {
            Blocking::Async
        } else if self.fns[fid].blocking || test_name.is_some() || (name == "main" && self.fns[fid].owner.is_none() && test_name.is_none()) {
            Blocking::Allowed
        } else {
            Blocking::NeedsAttr(info.decl.map(|d| d.attrs.first().map(|a| a.span.lo).unwrap_or(d.span.lo)).unwrap_or(0))
        };
        let tparams = self.fns[fid].tparams.clone();
        let ret_ref = self.fns[fid].ret_ref;
        self.cur_ret_ref = ret_ref;
        self.generic_scope = self.scope_of(&tparams);
        self.cur.tparams = tparams.clone();
        let mut params = vec![];
        // A copied parameter is owned inside the function.
        let pinfo: Vec<(String, ParamMode, Ty, Span)> = self.fns[fid]
            .params
            .iter()
            .map(|p| match &p.copied {
                Some(t) => (p.name.clone(), ParamMode::Own, t.clone(), p.name_span),
                None => (p.name.clone(), p.mode, p.ty.clone(), p.name_span),
            })
            .collect();
        // C calls an exported function, and an `extern fn` is a C function: both have C's
        // signature, of types C can take, passed by value.
        let c_side = if is_extern {
            Some("an `extern fn`")
        } else if self.fns[fid].export.is_some() {
            Some("an `@export fn`")
        } else {
            None
        };
        if let Some(what) = c_side {
            let rs = ret_span.unwrap_or(self.fns[fid].span);
            self.c_type_check(&ret, rs, what, "return");
        }
        for (pname, mode, ty, span) in pinfo {
            if let Some(what) = c_side {
                if mode != ParamMode::Read {
                    let m = if mode == ParamMode::Mut { "mut" } else { "own" };
                    self.err(Diagnostic::new("E0605", format!("{} cannot take `{} {}`", what, m, pname), span, "C passes every argument by value; pass a pointer to change the caller's value"));
                } else {
                    self.c_type_check(&ty, span, what, "take");
                }
            }
            // A task keeps its arguments until it finishes, after its caller may have moved on.
            // (An async `drop` is E0141.)
            let async_drop = name == "drop" && self.fns[fid].owner.is_some();
            if is_async && !async_drop && (mode == ParamMode::Mut || (mode == ParamMode::Read && self.is_owned(&ty) && !ty.is_poison())) {
                let shown = self.show(&ty);
                let msg = if mode == ParamMode::Mut {
                    format!("an async function cannot take `mut {}`", pname)
                } else {
                    if pname == "self" {
                        format!("an async method of `{}` must own `self`: write `own self`", shown)
                    } else {
                        format!("an async function must own `{}`: write `own {}: {}`", pname, pname, shown)
                    }
                };
                self.err(Diagnostic::new("E0705", msg, span, "the task keeps its arguments until it finishes, after its caller has moved on"));
            }
            if is_async && !ty.is_poison() && (is_view_type(&ty) || matches!(ty, Ty::Iter(_)) || (mode == ParamMode::Read && matches!(ty, Ty::Fn(..)))) {
                let shown = self.show(&ty);
                let what = if matches!(ty, Ty::Fn(..)) { "a borrowed closure" } else { "a view" };
                self.err(Diagnostic::new(
                    "E0705",
                    format!("an async function cannot take {} `{}: {}`", what, pname, shown),
                    span,
                    "the task keeps its arguments until it finishes, so they must own their data",
                ));
            }
            let id = self.new_local(&pname, ty, LocalKind::Param(mode), mode == ParamMode::Mut || mode == ParamMode::Own, span, None);
            self.cur.locals[id].sources = if mode == ParamMode::Own { vec![ViewSource::Owner(id)] } else { vec![ViewSource::Param] };
            params.push(id);
        }
        let mut block = self.block(body);
        last_use_moves(&mut block, &self.cur.local_refs, &self.cur.deferred);
        if is_async {
            self.lift_awaits(&mut block);
        }
        self.generic_scope.clear();
        self.cur_ret_ref = false;
        // Every path must return a value, unless the function returns nothing.
        let returns_nothing = ret == Ty::Void || ret == Ty::Result(Box::new(Ty::Void), Box::new(Ty::Error)) || matches!(&ret, Ty::Result(v, _) if **v == Ty::Void);
        if !returns_nothing && !ret.is_poison() && !always_returns(&block) && !is_extern {
            let span = self.fns[fid].span;
            let shown = self.show(&ret);
            let mut d = Diagnostic::new("E0402", format!("`{}` does not return a value on every path", name), span, format!("`{}` must return {} `{}`", name, article(&shown), shown));
            if let Some(rs) = ret_span {
                d = d.related(rs, "declared return type");
            }
            // `n + 1` on the last line, which other languages return.
            if let (Some(ast::Stmt::Expr(last)), Some(ir::Stmt::Expr(x))) = (body.stmts.last(), block.stmts.last()) {
                let value = |t: &Ty| matches!(t, Ty::Result(v, _) | Ty::Option(v) if self.can_coerce(&x.ty, v));
                if !matches!(x.ty, Ty::Void | Ty::Never | Ty::Poison) && !matches!(last.kind, ast::ExprKind::If(_) | ast::ExprKind::Match(_)) {
                    if self.can_coerce(&x.ty, &ret) || value(&ret) {
                        let line = self.line_of(last.span);
                        d = d.suggestion(format!("give back the last value: add `return` before `{}` on line {}", self.text(last.span), line), vec![edit(Span::empty_at(last.span.lo), "return ")]);
                    } else {
                        d = d.related(last.span, "a value is given back with `return`");
                    }
                }
            }
            self.err(d);
        }
        // Local naming.
        let mut naming = vec![];
        for (i, l) in self.cur.locals.iter().enumerate() {
            if l.name != "_" && !is_snake(&l.name) && l.name != "self" {
                let kind = if matches!(l.kind, LocalKind::Param(_)) { "parameter" } else { "variable" };
                naming.push((kind, l.name.clone(), l.decl, self.cur.local_refs[i].clone()));
            }
        }
        for (kind, lname, decl, uses) in naming {
            let fixed = to_snake(&lname);
            self.naming_error(kind, "snake_case", &lname, decl, uses, fixed);
        }
        let ctx = std::mem::replace(&mut self.cur, Ctx::global());
        self.index_ctx(&ctx);
        let mut locals = ctx.locals;
        // Parameters passed by pointer.
        for &p in &params {
            let l = &mut locals[p];
            l.by_ref = match l.kind {
                LocalKind::Param(ParamMode::Mut) => true,
                LocalKind::Param(ParamMode::Read) => !is_extern && !crate::codegen::pass_by_value(&l.ty, &self.structs_sizes(&l.ty)),
                _ => false,
            };
        }
        self.out[fid] = Some(ir::Function {
            span: self.fns[fid].span,
            name,
            c_name,
            params,
            ret,
            locals,
            body: block,
            reorder,
            noinline,
            inline,
            is_test: test_name,
            tparams,
            ret_ref,
            closure: None,
            is_async,
            is_extern,
            export: self.fns[fid].export.clone(),
        });
    }

    /// The layouts `codegen::size_align` needs for a value of type `t`: those of the structs
    /// and enums it holds by value. Describing every type for each parameter made checking a
    /// large program slow.
    fn structs_sizes(&self, t: &Ty) -> SomeLayouts {
        // Kept by number rather than in vectors as long as the program's lists of types:
        // making those for each parameter was the most of checking a large program.
        let mut l = SomeLayouts::default();
        let mut todo = vec![t.clone()];
        while let Some(t) = todo.pop() {
            match t {
                Ty::Struct(i) if !l.structs.contains_key(&i) => {
                    let fields: Vec<Ty> = self.structs[i].fields.iter().map(|f| f.ty.clone()).collect();
                    todo.extend(fields.iter().cloned());
                    l.structs.insert(i, fields);
                }
                Ty::Enum(i) if !l.enums.contains_key(&i) => {
                    let variants: Vec<Vec<Ty>> = self.enums[i].variants.iter().map(|v| v.fields.iter().map(|f| f.ty.clone()).collect()).collect();
                    todo.extend(variants.iter().flatten().cloned());
                    l.enums.insert(i, variants);
                }
                Ty::Option(a) | Ty::Array(a, _) => todo.push(*a),
                Ty::Result(a, b) => todo.extend([*a, *b]),
                Ty::Tuple(ts) => todo.extend(ts),
                _ => {}
            }
        }
        // A type that holds itself by value is an error reported elsewhere (E0120), and would
        // have no size: it is given none here rather than sizing it forever.
        let by_value = |t: &Ty, out: &mut Vec<(bool, usize)>| {
            let mut stack = vec![t.clone()];
            while let Some(t) = stack.pop() {
                match t {
                    Ty::Struct(i) => out.push((true, i)),
                    Ty::Enum(i) => out.push((false, i)),
                    Ty::Option(a) | Ty::Array(a, _) => stack.push(*a),
                    Ty::Result(a, b) => stack.extend([*a, *b]),
                    Ty::Tuple(ts) => stack.extend(ts),
                    _ => {}
                }
            }
        };
        use crate::codegen::FieldTypes;
        let fields_of = |l: &SomeLayouts, (is_struct, i): (bool, usize)| -> Vec<Ty> { if is_struct { l.struct_fields(i).to_vec() } else { l.enum_variants(i).iter().flatten().cloned().collect() } };
        let mut nodes: Vec<(bool, usize)> = l.structs.keys().map(|&i| (true, i)).chain(l.enums.keys().map(|&i| (false, i))).collect();
        nodes.sort_by_key(|&(s, i)| (!s, i));
        for node in nodes {
            let mut seen = HashSet::new();
            let mut todo = vec![];
            for t in fields_of(&l, node) {
                by_value(&t, &mut todo);
            }
            let mut cyclic = false;
            while let Some(n) = todo.pop() {
                if n == node {
                    cyclic = true;
                    break;
                }
                if seen.insert(n) {
                    for t in fields_of(&l, n) {
                        by_value(&t, &mut todo);
                    }
                }
            }
            if cyclic {
                if node.0 {
                    l.structs.insert(node.1, vec![]);
                } else {
                    l.enums.insert(node.1, vec![]);
                }
            }
        }
        l
    }

    fn block(&mut self, b: &ast::Block) -> ir::Block {
        self.push_scope();
        let mut stmts = vec![];
        for s in &b.stmts {
            self.stmt(s, &mut stmts);
        }
        self.pop_scope();
        ir::Block { stmts }
    }

    // ---------- statements ----------

    fn stmt(&mut self, s: &ast::Stmt, out: &mut Vec<ir::Stmt>) {
        let start = out.len();
        self.stmt_kind(s, out);
        for d in double_locks(&out[start..], self.src) {
            self.err(d);
        }
    }

    fn stmt_kind(&mut self, s: &ast::Stmt, out: &mut Vec<ir::Stmt>) {
        if !self.cur.kids.is_empty() {
            if self.kids_refuse(s) {
                return;
            }
            if self.cur.kids_active {
                if let ast::Stmt::Expr(e) = s {
                    if !matches!(e.kind, ast::ExprKind::If(_) | ast::ExprKind::Match(_)) {
                        self.kids_element(e, out);
                        return;
                    }
                }
            }
        }
        match s {
            ast::Stmt::Select { arms, span } => self.select_stmt(arms, *span, out),
            ast::Stmt::Unsafe { body, .. } => {
                let saved = std::mem::replace(&mut self.cur.unsafe_ok, true);
                let b = self.block(body);
                self.cur.unsafe_ok = saved;
                out.push(ir::Stmt::Block(b));
            }
            ast::Stmt::Defer { expr, span } => {
                let e = self.expr(expr, None);
                let mut early = None;
                ir::walk_expr(&e, &mut |x| {
                    if matches!(x.kind, K::Try(..)) && early.is_none() {
                        early = Some(x.span);
                    }
                });
                if let Some(at) = early {
                    self.err(Diagnostic::new("E0406", "`?` cannot be used in `defer`", at, "the deferred code runs while the block is already exiting; handle the error here"));
                }
                if self.cur.is_async && has_await(&e) {
                    self.err(Diagnostic::new("E0707", "`await` cannot be used in `defer`", *span, "the deferred code also runs when the task is cancelled"));
                }
                let mut used = vec![];
                ir::walk_expr(&e, &mut |x| {
                    if let K::Local(id) = x.kind {
                        used.push(id);
                    }
                });
                self.cur.deferred.extend(used);
                out.push(ir::Stmt::Defer(e));
            }
            ast::Stmt::Let { kw, is_var, binding, ty, value } => self.let_stmt(*kw, *is_var, binding, ty.as_ref(), value, out),
            ast::Stmt::MutLet { kw, name, ty, value } => self.mut_let(*kw, name, ty.as_ref(), value, out),
            ast::Stmt::Assign { target, op, op_span, value } => self.assign(target, *op, *op_span, value, out),
            ast::Stmt::Expr(e) => match &e.kind {
                ast::ExprKind::If(ifx) => {
                    let st = self.if_stmt(ifx);
                    out.push(st);
                }
                ast::ExprKind::Match(m) => {
                    let (m, keep) = self.check_match(m, None, e.span);
                    let st = ir::Stmt::Match(Box::new(m));
                    out.push(match keep {
                        Some(keep) => ir::Stmt::Block(ir::Block { stmts: vec![keep, st] }),
                        None => st,
                    });
                }
                _ => {
                    let x = self.expr(e, None);
                    self.unused_result(&x, e.span);
                    out.push(ir::Stmt::Expr(x));
                }
            },
            ast::Stmt::While { cond, body, .. } => {
                let c = self.expr_as(cond, &Ty::Bool);
                self.cur.loops += 1;
                let b = self.block(body);
                self.cur.loops -= 1;
                out.push(ir::Stmt::While { cond: c, body: b });
            }
            ast::Stmt::For { is_mut, first, second, iter, body, span } => {
                let st = self.for_stmt(*is_mut, first, second.as_ref(), iter, body, *span);
                out.push(st);
            }
            ast::Stmt::Return { value, span } => {
                let blocked = if let Some(why) = self.cur.no_return {
                    self.err(Diagnostic::new("E0405", format!("`return` cannot be used inside {}", why), *span, "the block's last line is its result"));
                    true
                } else if self.cur.inline_closures > 0 {
                    self.err(Diagnostic::new(
                        "E0405",
                        "`return` cannot be used inside a closure passed to an iterator method",
                        *span,
                        "write the result as the closure's expression",
                    ));
                    true
                } else {
                    false
                };
                if blocked {
                    if let Some(v) = value {
                        self.expr(v, None);
                    }
                    out.push(ir::Stmt::Expr(ir::Expr::poison(*span)));
                    return;
                }
                if self.cur.infer_ret && self.cur.ret.is_poison() {
                    // The first `return` decides a closure's return type.
                    let t = match value {
                        Some(v) => {
                            let x = self.expr(v, None);
                            let x = self.settle_ret(x, v.span);
                            let t = self.cur.ret.clone();
                            let x = if t == Ty::Void { x } else { self.consume(x) };
                            self.check_returned_view(&x);
                            out.push(ir::Stmt::Return(Some(x)));
                            return;
                        }
                        None => Ty::Void,
                    };
                    let _ = t;
                    self.settle_ret_void(*span);
                }
                let ret = self.cur.ret.clone();
                let v = match value {
                    Some(v) => {
                        if ret == Ty::Void {
                            let x = self.expr(v, None);
                            if x.ty != Ty::Void && !x.ty.is_poison() {
                                let fname = self.cur.fn_name.clone();
                                self.err(Diagnostic::new("E0101", format!("`{}` does not return a value", fname), v.span, "remove this value, or declare a return type"));
                            }
                            Some(x)
                        } else {
                            let x = self.expr_as(v, &ret);
                            if self.cur_ret_ref {
                                self.check_returned_ref(&x);
                                Some(x)
                            } else {
                                let x = if ret.is_poison() { x } else { self.consume(x) };
                                self.check_returned_view(&x);
                                Some(x)
                            }
                        }
                    }
                    None => {
                        let ok_void = ret == Ty::Void || matches!(&ret, Ty::Result(v, _) if **v == Ty::Void);
                        if !ok_void && !ret.is_poison() {
                            let shown = self.show(&ret);
                            self.err(Diagnostic::new("E0101", format!("expected a value of type `{}` after `return`", shown), *span, "a value is needed here"));
                        }
                        None
                    }
                };
                out.push(ir::Stmt::Return(v));
            }
            ast::Stmt::Break(span) | ast::Stmt::Continue(span) => {
                let word = if matches!(s, ast::Stmt::Break(_)) { "break" } else { "continue" };
                if self.cur.loops == 0 {
                    self.err(Diagnostic::new("E0403", format!("`{}` outside of a loop", word), *span, "not inside `while` or `for`"));
                } else if self.cur.kids.last().is_some_and(|k| k.loops == self.cur.loops) {
                    self.err(Diagnostic::new("E0405", format!("`{}` cannot leave a children block", word), *span, "it may end a loop inside the block, not one around the call"));
                }
                out.push(if matches!(s, ast::Stmt::Break(_)) { ir::Stmt::Break } else { ir::Stmt::Continue });
            }
            ast::Stmt::Assert { cond, span } => {
                let c = self.expr_as(cond, &Ty::Bool);
                self.assert_effects(&c, cond.span, *span);
                out.push(ir::Stmt::Assert(c, *span));
            }
        }
    }

    /// A statement a children block cannot hold (SPEC.md section 8.2): reported, with its
    /// expressions checked, and `true`.
    fn kids_refuse(&mut self, s: &ast::Stmt) -> bool {
        let (what, span, exprs): (&str, Span, Vec<&ast::Expr>) = match s {
            ast::Stmt::Assign { target, value, op_span, .. } => ("an assignment", Span { lo: target.span.lo, hi: value.span.hi.max(op_span.hi) }, vec![target, value]),
            ast::Stmt::Return { value, span } => ("`return`", *span, value.iter().collect()),
            ast::Stmt::Defer { expr, span } => ("`defer`", *span, vec![expr]),
            ast::Stmt::Select { span, .. } => ("`select`", *span, vec![]),
            _ => return false,
        };
        self.err(Diagnostic::new(
            "E0405",
            format!("{} cannot be used in a children block", what),
            span,
            "the block after the call lists the elements of a list; it does not run as a function",
        ));
        for e in exprs {
            self.expr(e, None);
        }
        true
    }

    /// An expression statement of a children block: a value of the element type is pushed
    /// onto the block's list, and a `void` one runs and adds nothing.
    fn kids_element(&mut self, e: &ast::Expr, out: &mut Vec<ir::Stmt>) {
        let elem = self.cur.kids.last().unwrap().elem.clone();
        let v = self.expr(e, elem.as_ref());
        if matches!(v.ty, Ty::Void | Ty::Never) || v.ty.is_poison() {
            out.push(ir::Stmt::Expr(v));
            return;
        }
        let elem = match elem {
            Some(t) if self.can_coerce(&v.ty, &t) => t,
            Some(t) => {
                let (want, found) = (self.show(&t), self.show(&v.ty));
                let k = self.cur.kids.last().unwrap();
                let (param, at) = (k.param.clone(), k.param_span);
                let mut d = Diagnostic::new(
                    "E0407",
                    format!("expected an element of type `{}`, or a call that returns nothing, found `{}`", want, found),
                    e.span,
                    format!("each line of this block adds an element to `{}`", param),
                )
                .related(at, format!("`{}` is a list of `{}`", param, want));
                if matches!(&v.ty, Ty::Result(inner, _) if self.can_coerce(inner, &t)) && self.can_propagate(&v.ty) {
                    d = d.suggestion(format!("pass the error to the caller: {}", self.add_after(e.span, "?")), self.src.with_suffix(e.span, "?").1);
                }
                self.err(d);
                out.push(ir::Stmt::Expr(ir::Expr::poison(e.span)));
                return;
            }
            None => {
                if let Ty::Iter(_) = v.ty {
                    self.unfinished_iter(e.span);
                    return;
                }
                let t = v.ty.clone();
                let k = self.cur.kids.last_mut().unwrap();
                k.elem = Some(t.clone());
                let list = k.list;
                self.cur.locals[list].ty = Ty::List(Box::new(t.clone()));
                t
            }
        };
        let v = self.coerce(v, &elem);
        let v = self.consume(v);
        let loops = self.cur.loops;
        let k = self.cur.kids.last_mut().unwrap();
        if k.loops == loops {
            k.count += 1;
        }
        let list = k.list;
        let list = self.mk(K::Local(list), Ty::List(Box::new(elem)), e.span);
        let push = self.mk(K::Builtin(Builtin::ListPush, vec![ir::Arg { expr: list, mode: ParamMode::Mut }, ir::Arg { expr: v, mode: ParamMode::Own }]), Ty::Void, e.span);
        out.push(ir::Stmt::Expr(push));
    }

    /// A children block (SPEC.md section 8.2): the list of the values its statements give,
    /// in the order they run, for parameter `param` of element type `elem` (`None` when the
    /// first value tells it). It is a block that makes the list with room for the elements
    /// written outside loops, pushes each, and gives the list.
    fn children_block(&mut self, b: &ast::Block, elem: Option<Ty>, param: &str, param_span: Span, span: Span) -> ir::Expr {
        let start = Ty::List(Box::new(elem.clone().unwrap_or(Ty::Poison)));
        let list = self.hidden_local("children", start, LocalKind::Owning, true, span);
        let loops = self.cur.loops;
        self.cur.kids.push(Kids { list, elem, loops, count: 0, param: param.to_string(), param_span });
        let was = std::mem::replace(&mut self.cur.kids_active, true);
        let body = self.block(b);
        self.cur.kids_active = was;
        let k = self.cur.kids.pop().unwrap();
        let Some(elem) = k.elem else {
            self.err(Diagnostic::new("E0107", "cannot tell the element type of this children block", span, format!("it adds no element; write the type out, as in `List<i64>.new()` for `{}`", param)));
            return ir::Expr::poison(span);
        };
        let lt = Ty::List(Box::new(elem));
        self.cur.locals[list].ty = lt.clone();
        let init = if k.count == 0 {
            self.mk(K::Builtin(Builtin::ListNew, vec![]), lt.clone(), span)
        } else {
            let n = self.mk(K::Int(k.count as i128), I64, span);
            self.mk(K::Builtin(Builtin::ListWithCapacity, vec![ir::Arg { expr: n, mode: ParamMode::Read }]), lt.clone(), span)
        };
        let stmts = vec![ir::Stmt::Let { local: list, init }, ir::Stmt::Block(body)];
        let local = self.mk(K::Local(list), lt.clone(), span);
        let tail = self.mk(K::Move(Box::new(local)), lt.clone(), span);
        self.mk(K::Block(Box::new(ir::Block { stmts }), Some(Box::new(tail))), lt, span)
    }

    fn unfinished_iter(&mut self, span: Span) {
        self.err(Diagnostic::new(
            "E0135",
            "an iterator chain must end with a method that gives a value, such as `to_list()`, `count()` or `find(...)`",
            span,
            "this chain produces no value yet",
        ));
    }

    fn unused_result(&mut self, x: &ir::Expr, span: Span) {
        if let Ty::Iter(_) = x.ty {
            self.unfinished_iter(span);
            return;
        }
        if let Ty::Result(_, _) = x.ty {
            let text = self.text(span);
            let mut d = Diagnostic::new("E0117", "this `Result` is not used", span, "an error here would be silently lost");
            if self.can_propagate(&x.ty) {
                d = d.suggestion(format!("pass the error to the caller: {}", self.add_after(span, "?")), self.src.with_suffix(span, "?").1);
            }
            d = d.suggestion(format!("discard it on purpose: write `_ = {}`", text), vec![edit(Span::empty_at(span.lo), "_ = ")]);
            self.err(d);
        }
        if let Ty::Task(_) = x.ty {
            let (title, label) = if matches!(x.kind, K::Builtin(Builtin::Spawn, _)) {
                ("nothing waits for this job, so it may never run", "its task is dropped here, which cancels a job that has not started")
            } else {
                ("this task is never awaited, so it is cancelled", "its task is dropped here, before it has run")
            };
            let d = Diagnostic::warning("W0006", title, span, label);
            let d = self.task_fixes(d, &x.ty, span);
            self.warn(d);
        }
    }

    /// A `const` or `var` that holds an async function's task nothing uses, in a block that never
    /// waits after it: the task ends with the block, before it has run. One that lives in a block
    /// that waits runs meanwhile, which may be all it is for, as a server's does.
    fn unused_task_local(&mut self, id: usize) {
        let Some(&(_, awaits)) = self.cur.task_locals.iter().find(|(x, _)| *x == id) else { return };
        if !self.cur.is_async || awaits != self.cur.awaits || !self.cur.local_refs[id].is_empty() {
            return;
        }
        let l = &self.cur.locals[id];
        let (name, at) = (l.name.clone(), l.decl);
        let d = Diagnostic::warning("W0006", "this task is never awaited, so it is cancelled", at, format!("`{}` is dropped at the end of its block, before its task has run; `await {}` waits for it", name, name));
        self.warn(d);
    }

    /// The ways to have a task that is dropped at `span` run: `await` in async code, and `detach`.
    fn task_fixes(&self, mut d: Diagnostic, ty: &Ty, span: Span) -> Diagnostic {
        let Ty::Task(inner) = ty else { return d };
        if self.cur.is_async && self.cur.inline_closures == 0 {
            let text = self.text(span);
            d = if !matches!(**inner, Ty::Result(..)) {
                d.suggestion(format!("wait for it: write `await {}`", text), vec![edit(Span::empty_at(span.lo), "await ")])
            } else if self.can_propagate(inner) {
                d.suggestion(
                    format!("wait for it, and pass its error on: write `await {}?`", text),
                    vec![edit(Span::empty_at(span.lo), "await "), edit(Span::empty_at(span.hi), "?")],
                )
            } else {
                d.suggestion(format!("wait for it, and discard its error on purpose: write `_ = await {}`", text), vec![edit(Span::empty_at(span.lo), "_ = await ")])
            };
        }
        d.suggestion("let it run on its own to its end: add `.detach()`", vec![edit(Span::empty_at(span.hi), ".detach()")])
    }

    fn can_propagate(&self, t: &Ty) -> bool {
        match (t, &self.cur.ret) {
            (Ty::Result(_, e1), Ty::Result(_, e2)) => e1 == e2,
            (Ty::Option(_), Ty::Option(_)) => true,
            _ => false,
        }
    }

    fn let_stmt(&mut self, kw: Span, is_var: bool, binding: &ast::Binding, ty: Option<&ast::TypeExpr>, value: &ast::Expr, out: &mut Vec<ir::Stmt>) {
        let annotated = ty.is_some();
        let declared = ty.map(|t| self.resolve_type(t));
        let init = match &declared {
            Some(t) => self.expr_as(value, t),
            None => self.expr(value, None),
        };
        if init.ty == Ty::Void {
            self.err(Diagnostic::new("E0101", "this expression has no value", value.span, "it returns `void`"));
        }
        if let Ty::Iter(_) = init.ty {
            self.unfinished_iter(value.span);
        }
        self.bind_value(kw, is_var, binding, annotated, init, value.span, out);
    }

    /// Binds a checked value to the names of a `const` or `var`.
    #[allow(clippy::too_many_arguments)]
    fn bind_value(&mut self, kw: Span, is_var: bool, binding: &ast::Binding, annotated: bool, init: ir::Expr, value_span: Span, out: &mut Vec<ir::Stmt>) {
        match binding {
            ast::Binding::Name(name) => {
                let owned = self.is_owned(&init.ty);
                // `var x = map.get_or_insert(k, d)` would copy a plain value out of its slot, and
                // changes to `x` would never reach the map.
                if let (true, false, K::Builtin(Builtin::MapSlot, args)) = (is_var, owned, &init.kind) {
                    let map = self.text(args[0].expr.span);
                    self.err(
                        Diagnostic::new(
                            "E0211",
                            format!("`var {}` would hold a copy of the value, not its place in `{}`", name.name, map),
                            name.span,
                            format!("changes to `{}` would not reach `{}`", name.name, map),
                        )
                        .related(value_span, "this is the value's place: name it with `mut` to change it there, or use `const` to only read it")
                        .suggestion(format!("name the value's place: change `var` to `mut` on line {}", self.line_of(kw)), vec![edit(kw, "mut")]),
                    );
                }
                let cat = self.category(&init);
                let view = owned && !matches!(cat, Cat::Owned | Cat::Place { bare: true, .. }) && !matches!(init.ty, Ty::Shared(..) | Ty::Weak(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_));
                if view {
                    self.no_locked_view(&init);
                }
                let nameable = view && nameable_place(&init) && !through_view(&init) && self.could_change(&init);
                let init = if view { init } else { self.consume(init) };
                let sources = self.view_sources(&init);
                let kind = if view { LocalKind::View } else { LocalKind::Owning };
                let ty = init.ty.clone();
                let id = self.new_local(&name.name, ty, kind, is_var, name.span, Some(kw));
                if nameable {
                    self.cur.place_views.push((id, kw));
                }
                if !annotated {
                    self.cur.inferred.push(id);
                }
                if let Ty::Task(_) = self.cur.locals[id].ty {
                    self.cur.task_locals.push((id, self.cur.awaits));
                }
                self.cur.locals[id].sources = sources;
                out.push(ir::Stmt::Let { local: id, init });
            }
            ast::Binding::Discard(_) => out.push(ir::Stmt::Discard(init)),
            ast::Binding::Tuple(items, span) => {
                let elems = match &init.ty {
                    Ty::Tuple(ts) if ts.len() == items.len() => ts.clone(),
                    Ty::Poison => vec![Ty::Poison; items.len()],
                    other => {
                        let shown = self.show(other);
                        self.err(Diagnostic::new(
                            "E0101",
                            format!("expected a tuple of {} values, found `{}`", items.len(), shown),
                            value_span,
                            "this value cannot be split this way",
                        ));
                        vec![Ty::Poison; items.len()]
                    }
                };
                let owned = self.is_owned(&init.ty);
                let cat = self.category(&init);
                let view = owned && !matches!(cat, Cat::Owned | Cat::Place { bare: true, .. }) && !matches!(init.ty, Ty::Shared(..) | Ty::Weak(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_));
                if view {
                    self.no_locked_view(&init);
                }
                let init = if view { init } else { self.consume(init) };
                let mut locals = vec![];
                for (b, t) in items.iter().zip(elems) {
                    match b {
                        ast::Binding::Name(n) => {
                            let kind = if view && self.is_owned(&t) { LocalKind::View } else { LocalKind::Owning };
                            locals.push(Some(self.new_local(&n.name, t, kind, is_var, n.span, Some(kw))));
                        }
                        ast::Binding::Discard(_) => locals.push(None),
                        ast::Binding::Tuple(_, s) => {
                            self.err(unsupported("nested tuple bindings", *s));
                            locals.push(None);
                        }
                    }
                }
                let _ = span;
                out.push(ir::Stmt::LetTuple { locals, init, owning: !view });
            }
        }
    }

    /// `select { ... }`. In async code each arm awaits a task: every task starts, in the order
    /// written, the first to finish (the first written, if several have) gives its arm its value,
    /// and the others are cancelled, so a receive that lost gives its value back to the channel.
    /// Elsewhere each arm receives from a channel with `receive_blocking()`, or waits
    /// `time.sleep_blocking(ms)`, and only the arm that wins takes a value.
    ///
    /// It becomes a block: the tasks (or channels) in hidden variables, the index of the arm that
    /// won, and a `match` on it whose arms first settle every task, so each leaves the same way.
    fn select_stmt(&mut self, arms: &[ast::SelectArm], span: Span, out: &mut Vec<ir::Stmt>) {
        if arms.is_empty() {
            self.err(Diagnostic::new("E0714", "a `select` needs at least one arm", span, "add an arm such as `const v = await ch.receive() => ...`"));
            return;
        }
        let is_async = self.cur.is_async;
        self.push_scope();
        let mut stmts = vec![];
        // Each arm's operand: a task (async), or a channel or milliseconds (blocking).
        enum Op {
            Task(usize, Ty),
            Receive(usize, usize, Ty),
            Sleep(usize),
            Bad,
        }
        let mut ops = vec![];
        let mut sleep_arm: Option<Span> = None;
        // Outside async code the `select` waits, once, however many arms wait.
        let outer_blocking = if is_async {
            None
        } else {
            self.blocking_call("select", span);
            Some(std::mem::replace(&mut self.cur.blocking, Blocking::Allowed))
        };
        for arm in arms {
            let w = self.expr(&arm.wait, None);
            if w.ty.is_poison() {
                ops.push(Op::Bad);
                continue;
            }
            let wspan = arm.wait.span;
            match w.kind {
                K::Await(task) if is_async => {
                    let rt = w.ty.clone();
                    let tty = task.ty.clone();
                    let id = self.lift_local(tty, LocalKind::Owning, wspan);
                    stmts.push(ir::Stmt::Let { local: id, init: *task });
                    ops.push(Op::Task(id, rt));
                }
                K::Builtin(Builtin::ChanReceiveBlocking, mut args) if !is_async => {
                    let opt = w.ty.clone();
                    let ch = self.consume(args.remove(0).expr);
                    let cty = ch.ty.clone();
                    let c = self.lift_local(cty, LocalKind::Owning, wspan);
                    stmts.push(ir::Stmt::Let { local: c, init: ch });
                    let v = self.lift_local(opt.clone(), LocalKind::Owning, wspan);
                    self.cur.locals[v].mutable = true;
                    let none = self.mk(K::NoneLit, opt.clone(), wspan);
                    stmts.push(ir::Stmt::Let { local: v, init: none });
                    ops.push(Op::Receive(c, v, opt));
                }
                K::Builtin(Builtin::SleepBlocking, mut args) if !is_async => {
                    if let Some(first) = sleep_arm {
                        self.err(Diagnostic::new("E0714", "a `select` can wait for one time limit only", wspan, "a second time limit").related(first, "the first"));
                        ops.push(Op::Bad);
                        continue;
                    }
                    sleep_arm = Some(wspan);
                    let ms = args.remove(0).expr;
                    let id = self.lift_local(crate::types::I64, LocalKind::Owning, wspan);
                    stmts.push(ir::Stmt::Let { local: id, init: ms });
                    ops.push(Op::Sleep(id));
                }
                _ => {
                    let d = if is_async {
                        Diagnostic::new("E0714", "an arm of `select` in an async function waits for a task with `await`", wspan, "write `await` and a task here, as in `await ch.receive()` or `await time.sleep(100)`")
                    } else {
                        Diagnostic::new(
                            "E0714",
                            "an arm of `select` outside async code waits with `receive_blocking()` or `time.sleep_blocking(ms)`",
                            wspan,
                            "a `select` can only wait for these here; in an async function, arms `await` tasks",
                        )
                    };
                    self.err(d);
                    ops.push(Op::Bad);
                }
            }
        }
        if let Some(b) = outer_blocking {
            self.cur.blocking = b;
        }
        if ops.iter().any(|o| matches!(o, Op::Bad)) {
            // Still check the bodies, with the bindings unknown.
            for arm in arms {
                self.push_scope();
                if let Some((kw, b)) = &arm.binding {
                    let p = ir::Expr::poison(arm.wait.span);
                    let mut sink = vec![];
                    self.bind_value(*kw, false, b, false, p, arm.wait.span, &mut sink);
                }
                let _ = self.select_body(&arm.body);
                self.pop_scope();
            }
            self.pop_scope();
            return;
        }
        // The index of the arm that won.
        let idx = self.lift_local(crate::types::I64, LocalKind::Owning, span);
        let receives = ops.iter().filter(|o| matches!(o, Op::Receive(..))).count();
        let wait = if is_async {
            let mut targs = vec![];
            for o in &ops {
                if let Op::Task(id, _) = o {
                    let t = self.cur.locals[*id].ty.clone();
                    targs.push(ir::Arg { expr: self.mk(K::Local(*id), t, span), mode: ParamMode::Read });
                }
            }
            self.cur.awaits += 1;
            let first = self.mk(K::Builtin(Builtin::SelectFirst, targs), Ty::Task(Box::new(crate::types::I64)), span);
            self.mk(K::Await(Box::new(first)), crate::types::I64, span)
        } else {
            let mut bargs = vec![];
            let mut ms = None;
            for o in &ops {
                match o {
                    Op::Receive(c, v, opt) => {
                        let ct = self.cur.locals[*c].ty.clone();
                        bargs.push(ir::Arg { expr: self.mk(K::Local(*c), ct, span), mode: ParamMode::Read });
                        bargs.push(ir::Arg { expr: self.mk(K::Local(*v), opt.clone(), span), mode: ParamMode::Mut });
                    }
                    Op::Sleep(id) => ms = Some(self.mk(K::Local(*id), crate::types::I64, span)),
                    _ => {}
                }
            }
            if let Some(ms) = ms {
                bargs.push(ir::Arg { expr: ms, mode: ParamMode::Read });
            }
            self.mk(K::Builtin(Builtin::SelectBlocking, bargs), crate::types::I64, span)
        };
        stmts.push(ir::Stmt::Let { local: idx, init: wait });
        // Each arm settles every operand: the winner's value is taken, the others are dropped.
        let mut ir_arms = vec![];
        let mut next_receive = 0;
        for (i, (arm, op)) in arms.iter().zip(&ops).enumerate() {
            let index = match op {
                Op::Receive(..) => {
                    next_receive += 1;
                    next_receive - 1
                }
                Op::Sleep(_) => receives,
                _ => i,
            };
            self.push_scope();
            let mut body = vec![];
            let mut value = None;
            for (j, o) in ops.iter().enumerate() {
                match o {
                    Op::Task(id, rt) => {
                        let t = self.cur.locals[*id].ty.clone();
                        let local = self.mk(K::Local(*id), t.clone(), arm.wait.span);
                        let moved = self.mk(K::Move(Box::new(local)), t, arm.wait.span);
                        if i == j {
                            value = Some(self.mk(K::Await(Box::new(moved)), rt.clone(), arm.wait.span));
                        } else {
                            body.push(ir::Stmt::Expr(self.mk(K::Builtin(Builtin::TaskCancel, vec![ir::Arg { expr: moved, mode: ParamMode::Own }]), Ty::Void, arm.wait.span)));
                        }
                    }
                    Op::Receive(_, v, opt) => {
                        let local = self.mk(K::Local(*v), opt.clone(), arm.wait.span);
                        let moved = self.mk(K::Move(Box::new(local)), opt.clone(), arm.wait.span);
                        if i == j {
                            value = Some(moved);
                        } else {
                            body.push(ir::Stmt::Discard(moved));
                        }
                    }
                    Op::Sleep(_) if i == j => value = Some(self.mk(K::Block(Box::new(ir::Block { stmts: vec![] }), None), Ty::Void, arm.wait.span)),
                    _ => {}
                }
            }
            let value = value.unwrap();
            match &arm.binding {
                Some((kw, b)) => {
                    if value.ty == Ty::Void {
                        self.err(Diagnostic::new("E0101", "this arm waits for something with no value", arm.wait.span, "it gives `void`; remove the binding"));
                    }
                    self.bind_value(*kw, false, b, false, value, arm.wait.span, &mut body);
                }
                None => {
                    self.unused_result(&value, arm.wait.span);
                    body.push(if matches!(value.ty, Ty::Result(..)) { ir::Stmt::Discard(value) } else { ir::Stmt::Expr(value) });
                }
            }
            body.extend(self.select_body(&arm.body).stmts);
            self.pop_scope();
            let pat = if i + 1 == arms.len() { ir::Pat::Wild } else { ir::Pat::Int(index as i128) };
            ir_arms.push(ir::Arm { pats: vec![pat], guard: None, body: ir::ArmBody::Block(ir::Block { stmts: body }) });
        }
        let scrut = self.mk(K::Local(idx), crate::types::I64, span);
        stmts.push(ir::Stmt::Match(Box::new(ir::Match { scrut, arms: ir_arms, ty: Ty::Void, by_ref: false, chain: false })));
        self.pop_scope();
        out.push(ir::Stmt::Block(ir::Block { stmts }));
    }

    /// The body of a `select` arm, as statements.
    fn select_body(&mut self, body: &ast::ArmBody) -> ir::Block {
        match body {
            ast::ArmBody::Block(b) => self.block(b),
            ast::ArmBody::Expr(e) => {
                let mut stmts = vec![];
                self.stmt(&ast::Stmt::Expr(e.clone()), &mut stmts);
                ir::Block { stmts }
            }
        }
    }

    /// `mut name = place`: a name for a place in data owned elsewhere. Changes made through
    /// it go to the place; the moves checker keeps the owner untouched while it is in use.
    fn mut_let(&mut self, kw: Span, name: &ast::Ident, ty: Option<&ast::TypeExpr>, value: &ast::Expr, out: &mut Vec<ir::Stmt>) {
        let annotated = ty.is_some();
        let declared = ty.map(|t| self.resolve_type(t));
        let init = match &declared {
            Some(t) => self.expr_as(value, t),
            None => self.expr(value, None),
        };
        if init.ty.is_poison() || !self.no_locked_view(&init) {
            // Reported already.
        } else if !nameable_place(&init) || is_view_type(&init.ty) {
            let text = self.text(value.span);
            let ref_call = matches!(&init.kind, K::Call(f, _, _, _) if self.fns[*f].ret_ref);
            let view = is_view_type(&init.ty) || ref_call || through_view(&init);
            let mut d = if view {
                Diagnostic::new("E0213", format!("`mut {}` cannot name `{}`, which is reached through a view", name.name, text), value.span, "a view cannot change what it refers to; name the owner's place instead, or take a `mut` parameter")
            } else {
                Diagnostic::new("E0213", format!("`mut {}` needs a place to name, and `{}` is a temporary value", name.name, text), value.span, "only a variable, a field, an element or `map.get_or_insert(key, value)` can be named with `mut`")
            };
            if !view {
                let line = self.line_of(kw);
                d = d.suggestion(format!("keep the value in a new variable: change `mut` to `var` on line {}", line), vec![edit(kw, "var")]);
            }
            self.err(d);
        } else {
            self.check_mutable(&init, value.span, Some("named by `mut`"));
        }
        let owned = self.is_owned(&init.ty);
        let kind = if owned { LocalKind::View } else { LocalKind::Owning };
        let sources = self.view_sources(&init);
        let id = self.new_local(&name.name, init.ty.clone(), kind, true, name.span, Some(kw));
        if !annotated {
            self.cur.inferred.push(id);
        }
        self.cur.locals[id].sources = sources;
        // Also after an error, so that the uses report nothing more.
        self.cur.locals[id].by_ref = true;
        out.push(ir::Stmt::Let { local: id, init });
    }

    /// Whether `check_mutable` would accept the place, worked out without reporting anything.
    fn could_change(&self, target: &ir::Expr) -> bool {
        if through_pointer(target) {
            return true;
        }
        if let Some(m) = through_shared(target) {
            return m;
        }
        let Some(root) = place_root(target) else { return false };
        let l = &self.cur.locals[root];
        match l.kind {
            LocalKind::Param(ParamMode::Mut) => true,
            LocalKind::Param(_) | LocalKind::Capture(false) => false,
            LocalKind::View => l.by_ref && l.mutable,
            _ => l.mutable,
        }
    }

    /// Checks that `target` can be modified; reports E0201 and friends otherwise.
    fn check_mutable(&mut self, target: &ir::Expr, span: Span, action: Option<&str>) -> bool {
        // Memory behind a raw pointer can always be written; nothing checks it.
        if through_pointer(target) {
            return true;
        }
        // `shared mut` data may be changed through any handle; `shared` data never.
        match through_shared(target) {
            Some(true) => return true,
            Some(false) => {
                let text = self.text(span);
                let _ = action;
                if read_locked(target) {
                    self.err(Diagnostic::new(
                        "E0210",
                        format!("`{}` is locked for reading, so it cannot be modified", text),
                        span,
                        "other threads may be reading it too; lock it with `write()` to change it",
                    ));
                    return false;
                }
                self.err(Diagnostic::new(
                    "E0210",
                    format!("`{}` is inside a `shared` value, which can never be modified", text),
                    span,
                    "create the value with `shared mut` to change it through its handles",
                ));
                return false;
            }
            None => {}
        }
        let Some(root) = place_root(target) else {
            if target.ty.is_poison() {
                return false;
            }
            self.err(Diagnostic::new("E0205", "this value cannot be modified", span, "only variables and their fields can be modified"));
            return false;
        };
        if through_view(target) {
            self.err(Diagnostic::new("E0206", "this value is a view and cannot be modified", span, "it refers to data owned elsewhere"));
            return false;
        }
        let l = self.cur.locals[root].clone();
        let target_text = self.text(span);
        let is_bare = matches!(target.kind, K::Local(_));
        match l.kind {
            LocalKind::Param(ParamMode::Read) => {
                let msg = if l.name == "self" {
                    match action {
                        Some(_) => "cannot modify `self` in a method that takes `self`".to_string(),
                        None => format!("cannot assign to `{}` because `self` is read-only here", target_text),
                    }
                } else {
                    format!("cannot modify `{}` because it is a read-only parameter", l.name)
                };
                let mut d = Diagnostic::new("E0204", msg, span, action.map(|a| a.to_string()).unwrap_or("modified here".into()));
                if self.cur.mut_hints.contains(&root) {
                    // A closure given a value to change, which must say so, as a call does.
                    let line = self.line_of(l.decl);
                    d = d.related(l.decl, "declared without `mut`; the `fn` type expected lends it to be changed, which the closure must say, as a call does").fix(
                        format!("change `{}` to `mut {}` on line {}", l.name, l.name, line),
                        vec![edit(Span::empty_at(l.decl.lo), "mut ")],
                    );
                } else {
                    d = d.related(l.decl, if l.name == "self" { "declared read-only here; write `mut self` to allow changes" } else { "declared read-only here; write `mut` before it to allow changes" });
                }
                self.err(d);
                false
            }
            // An owned closure works on copies made when it was created; a change would never
            // reach the variable outside, and calling a `fn` value never changes it.
            LocalKind::Capture(false) => {
                self.err(
                    Diagnostic::new(
                        "E0209",
                        format!("cannot modify `{}` inside this closure", l.name),
                        span,
                        format!("this closure keeps its own copy of `{}`, so the change would not reach the `{}` declared here", l.name, l.name),
                    )
                    .related(l.decl, "keep state that changes between calls in a `shared mut` value and capture its handle, or in a struct with a `mut self` method"),
                );
                false
            }
            _ if !l.mutable => {
                let msg = if is_bare && action.is_none() {
                    format!("cannot assign to `{}` because it is declared `const`", l.name)
                } else {
                    format!("cannot modify `{}` because it is declared `const`", l.name)
                };
                let label = action.map(|a| a.to_string()).unwrap_or_else(|| "assignment here".into());
                let mut d = Diagnostic::new("E0201", msg, span, label);
                if let Some(kw) = l.kw {
                    let line = self.line_of(kw);
                    d = d.related(kw, "declared immutable here").fix(format!("change `const` to `var` on line {}", line), vec![edit(kw, "var")]);
                } else {
                    d = d.related(l.decl, "loop variables and pattern bindings cannot be modified");
                }
                self.err(d);
                false
            }
            // `for mut` elements and `mut` pattern bindings point into a value that may change.
            // A view may be pointed at something else (`view = other`), but nothing changes
            // through it: not its parts, and not by a method or a `mut` argument. Growing a
            // list through a view would leave its owner holding freed memory.
            LocalKind::View if (!is_bare || action.is_some()) && !(l.by_ref && l.mutable) => {
                let owner = l.sources.iter().find_map(|s| match s {
                    ViewSource::Owner(id) if self.cur.locals[*id].name != l.name => Some(self.cur.locals[*id].name.clone()),
                    _ => None,
                });
                let label = match (&owner, action) {
                    (Some(o), Some(a)) => format!("{}, but `{}` is a view of `{}`; change `{}` itself, or copy with `.copy()` where `{}` is declared", a, l.name, o, o, l.name),
                    (Some(o), None) => format!("it is a view of `{}`; change `{}` itself, or copy with `.copy()` where `{}` is declared", o, o, l.name),
                    (None, _) => "it refers to data owned elsewhere; make an owned copy with `.copy()` where it is declared".to_string(),
                };
                let mut d = Diagnostic::new("E0206", format!("`{}` is a view and cannot be modified", l.name), span, label).related(l.decl, "declared here, as a view");
                if let Some(&(_, kw)) = self.cur.place_views.iter().find(|(id, _)| *id == root) {
                    let word = self.text(kw);
                    d = d.suggestion(format!("name the place itself: change `{}` to `mut` on line {}", word, self.line_of(kw)), vec![edit(kw, "mut")]);
                }
                self.err(d);
                false
            }
            _ => {
                self.note_prop_write(target, span);
                true
            }
        }
    }

    fn assign(&mut self, target: &ast::Expr, op: Option<BinOp>, op_span: Span, value: &ast::Expr, out: &mut Vec<ir::Stmt>) {
        if let ast::ExprKind::Name(n) = &target.kind {
            if n.name == "_" {
                if op.is_some() {
                    self.err(Diagnostic::new("E0001", "`_` can only be assigned with `=`", op_span, "use `=` here"));
                }
                let v = self.expr(value, None);
                out.push(ir::Stmt::Discard(v));
                return;
            }
        }
        let place = self.expr(target, None);
        if !is_place(&place) && !place.ty.is_poison() {
            self.err(Diagnostic::new("E0205", "this cannot be assigned to", target.span, "only variables, fields and elements can be assigned"));
            return;
        }
        self.check_mutable(&place, target.span, None);
        // `b += 1` on a `Box<i64>` changes the value inside it, which is written `b.* += 1`.
        if let (Some(op), Ty::Boxed(inner)) = (op, &place.ty) {
            if inner.is_numeric() {
                let text = self.text(target.span);
                self.err(
                    Diagnostic::new("E0104", format!("`{}=` needs a number, and `{}` is a `{}`", op.text(), text, self.show(&place.ty)), op_span, format!("the number inside the box is `{}.*`", text))
                        .fix(format!("change the number inside: write `{}.* {}=`", text, op.text()), vec![edit(Span::empty_at(target.span.hi), ".*")]),
                );
                self.expr(value, Some(inner));
                return;
            }
        }
        let ty = place.ty.clone();
        let v = self.expr_as(value, &ty);
        let v = match op {
            None => {
                // A `mut` binding or `for mut` element is a place in owned data, not a view to rebind.
                let target_view = place_root(&place).map(|r| self.cur.locals[r].kind == LocalKind::View && !(self.cur.locals[r].by_ref && self.cur.locals[r].mutable)).unwrap_or(false);
                if target_view && self.is_owned(&ty) {
                    if self.category(&v) == Cat::Owned {
                        self.err(Diagnostic::new("E0305", "a view cannot take ownership of a new value", value.span, "this value would have no owner"));
                    } else if let Some(owner) = self.shorter_owner(place_root(&place).unwrap(), &v) {
                        // `name = other` with `other` declared in a block inside the one `name`
                        // is declared in: `other` is freed at the end of that block.
                        let (oname, odecl) = (self.cur.locals[owner].name.clone(), self.cur.locals[owner].decl);
                        self.err(
                            Diagnostic::new("E0305", format!("`{}` would refer to `{}`, which is freed at the end of its block", self.text(target.span), oname), value.span, format!("`{}` is a view, and is used after `{}` is gone", self.text(target.span), oname))
                                .related(odecl, "declared here, in a block inside the view's"),
                        );
                    }
                    v
                } else if is_view_type(&ty) && !through_pointer(&place) && self.view_sources(&v).contains(&ViewSource::Temp) {
                    // A temporary lives until the end of the statement, so the view would outlive it.
                    let shown = self.show(&ty);
                    let owned = self.show(&self.owned_version(&ty));
                    self.err(Diagnostic::new(
                        "E0305",
                        format!("`{}` would refer to a value that is freed at the end of this statement", self.text(target.span)),
                        value.span,
                        format!("this is a new value, and `{}` is a view; make the variable a `{}` to keep it", shown, owned),
                    ));
                    v
                } else {
                    self.consume(v)
                }
            }
            Some(op) => {
                let ok = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => ty.is_numeric(),
                    _ => ty.is_int(),
                };
                if !ok && !ty.is_poison() {
                    let shown = self.show(&ty);
                    let target_text = self.text(target.span).to_string();
                    // A `String` or list is added to with `push`, which `+=` does in the
                    // languages most people come from.
                    let label = match (&op, &ty) {
                        (BinOp::Add, Ty::String) => format!("`{}` is a `String`: add to it with `{}.push(...)`", target_text, target_text),
                        (BinOp::Add, Ty::List(_)) => format!("`{}` is {} `{}`: add to it with `{}.push(...)` or `{}.extend(...)`", target_text, article(&shown), shown, target_text, target_text),
                        _ => format!("`{}` is {} `{}`", target_text, article(&shown), shown),
                    };
                    self.err(Diagnostic::new("E0104", format!("`{}=` cannot be used on `{}`", op.text(), shown), op_span, label));
                }
                v
            }
        };
        out.push(ir::Stmt::Assign { place, op, value: v, span: op_span });
    }

    /// For `view = value`: a local `value` is a view of (or is) that is declared in a block
    /// nested inside the one where `view` is declared, so freed before `view` is.
    fn shorter_owner(&self, view: usize, value: &ir::Expr) -> Option<usize> {
        let depth = |id: usize| self.cur.scopes.iter().position(|s| s.contains(&id));
        let vd = depth(view)?;
        let mut owners = vec![];
        if let Some(r) = place_root(value) {
            owners.push(r);
        }
        for s in self.view_sources(value) {
            if let ViewSource::Owner(o) = s {
                owners.push(o);
            }
        }
        owners.into_iter().find(|&o| o != view && self.cur.locals[o].kind == LocalKind::Owning && depth(o).map(|d| d > vd).unwrap_or(false))
    }

    fn if_stmt(&mut self, ifx: &ast::IfExpr) -> ir::Stmt {
        let (cond, then) = self.if_head(ifx);
        let els = match &ifx.else_ {
            None => None,
            Some(ast::Else::Block(b)) => Some(self.block(b)),
            Some(ast::Else::If(inner)) => Some(ir::Block { stmts: vec![self.if_stmt(inner)] }),
        };
        ir::Stmt::If { cond, then, els }
    }

    fn if_head(&mut self, ifx: &ast::IfExpr) -> (ir::Cond, ir::Block) {
        match &ifx.cond {
            ast::Cond::Expr(e) => {
                let c = self.expr_as(e, &Ty::Bool);
                let then = self.block(&ifx.then);
                (ir::Cond::Bool(c), then)
            }
            ast::Cond::Let { binding, value, .. } => {
                let opt = self.expr(value, None);
                let inner = match &opt.ty {
                    Ty::Option(t) => (**t).clone(),
                    Ty::Poison => Ty::Poison,
                    other => {
                        let shown = self.show(other);
                        self.err(Diagnostic::new(
                            "E0101",
                            format!("`if const` needs an optional value, found `{}`", shown),
                            value.span,
                            "this always has a value",
                        ));
                        Ty::Poison
                    }
                };
                self.push_scope();
                let local = match binding {
                    ast::Binding::Name(n) => {
                        // A new value (`if const x = list.pop()`) belongs to the binding.
                        let kind = if self.is_owned(&inner) && self.category(&opt) != Cat::Owned { LocalKind::View } else { LocalKind::Owning };
                        if kind == LocalKind::View {
                            self.no_locked_view(&opt);
                        }
                        let id = self.new_local(&n.name, inner, kind, false, n.span, None);
                        let srcs = self.view_sources(&opt);
                        self.cur.locals[id].sources = srcs;
                        Some(id)
                    }
                    ast::Binding::Discard(_) => None,
                    ast::Binding::Tuple(_, s) => {
                        self.err(unsupported("tuple bindings in `if const`", *s));
                        None
                    }
                };
                let then = self.block(&ifx.then);
                self.pop_scope();
                (ir::Cond::Some { local, opt }, then)
            }
        }
    }

    fn for_stmt(&mut self, is_mut: bool, first: &ast::Binding, second: Option<&ast::Binding>, iter: &ast::Expr, body: &ast::Block, span: Span) -> ir::Stmt {
        // Ranges, possibly with `.step(n)`.
        let mut range: Option<(&ast::Expr, &ast::Expr, bool, Option<&ast::Expr>)> = None;
        match &iter.kind {
            ast::ExprKind::Range { lo, hi, inclusive } => range = Some((lo, hi, *inclusive, None)),
            ast::ExprKind::Call { callee, args } => {
                if let ast::ExprKind::Field(base, name) = &callee.kind {
                    let mut b = &**base;
                    while let ast::ExprKind::Paren(inner) = &b.kind {
                        b = inner;
                    }
                    if let ast::ExprKind::Range { lo, hi, inclusive } = &b.kind {
                        if name.name == "step" && args.len() == 1 {
                            range = Some((lo, hi, *inclusive, Some(&args[0].value)));
                        }
                    }
                }
            }
            ast::ExprKind::Paren(inner) => {
                if let ast::ExprKind::Range { lo, hi, inclusive } = &inner.kind {
                    range = Some((lo, hi, *inclusive, None));
                }
            }
            _ => {}
        }
        if let Some((lo, hi, inclusive, step)) = range {
            let (lo_e, hi_e) = self.unify_pair(lo, hi, None);
            let kind = match &lo_e.ty {
                Ty::Int(k) => *k,
                Ty::Poison => IntKind::I64,
                other => {
                    let shown = self.show(other);
                    self.err(Diagnostic::new("E0101", format!("a range needs integers, found `{}`", shown), lo.span, "not an integer"));
                    IntKind::I64
                }
            };
            let step = step.map(|s| self.expr_as(s, &Ty::Int(kind)));
            if is_mut {
                self.err(Diagnostic::new("E0207", "`for mut` needs a list or array", span, "a range's values cannot be modified"));
            }
            if second.is_some() {
                self.err(Diagnostic::new("E0001", "a range gives one value per step", second.unwrap().span(), "remove this second name"));
            }
            self.push_scope();
            let var = match first {
                ast::Binding::Name(n) => Some(self.new_local(&n.name, Ty::Int(kind), LocalKind::Owning, false, n.span, None)),
                _ => None,
            };
            self.cur.loops += 1;
            let b = self.block(body);
            self.cur.loops -= 1;
            self.pop_scope();
            return ir::Stmt::ForRange { var, kind, lo: lo_e, hi: hi_e, inclusive, step, body: b, span };
        }
        let seq = self.expr(iter, None);
        let mut seq_ty = seq.ty.clone();
        let mut seq = seq;
        // The body runs between the steps of an unfinished chain, once the lock is released, so what the
        // chain goes through counts, whatever its steps make of it.
        if let (Ty::Iter(_), K::Iter(l)) = (&seq_ty, &seq.kind) {
            let kept = self.no_locked_view(&l.seq);
            if let (true, ir::IterSource::Split(sep)) = (kept, &l.source) {
                self.no_locked_view(sep);
            }
        } else if self.is_owned(&seq_ty) {
            self.no_locked_view(&seq);
        }
        while let Ty::Boxed(inner) | Ty::Shared(inner, _) = &seq_ty {
            let co = if matches!(seq_ty, Ty::Shared(..)) { Coerce::SharedDeref } else { Coerce::BoxDeref };
            let inner = (**inner).clone();
            seq = ir::Expr { kind: K::Coerce(co, Box::new(seq)), ty: inner.clone(), span: iter.span };
            seq_ty = inner;
        }
        if let (Ty::Iter(_), K::Iter(_)) = (&seq_ty, &seq.kind) {
            return self.for_chain(is_mut, first, second, seq, body, span);
        }
        if let Ty::Map(..) | Ty::Set(_) = &seq_ty {
            return self.for_collection(is_mut, first, second, seq, body, span);
        }
        let elem = match &seq_ty {
            Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => (**e).clone(),
            Ty::Poison => Ty::Poison,
            Ty::Str | Ty::String => {
                self.err(Diagnostic::new(
                    "E0101",
                    "`for` cannot loop over text directly",
                    iter.span,
                    "choose what to loop over: `.chars()`, `.bytes()`, `.lines()` or `.split(separator)`",
                ));
                Ty::Poison
            }
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0101", format!("`for` cannot iterate over `{}`", shown), iter.span, "expected a range, list, array or slice"));
                Ty::Poison
            }
        };
        if is_mut {
            if !matches!(seq_ty, Ty::Slice(_)) {
                self.check_mutable(&seq, iter.span, Some("modified by `for mut`"));
            } else {
                self.err(Diagnostic::new("E0206", "a slice is a view and its elements cannot be modified", iter.span, "use a `mut` list parameter instead"));
            }
        }
        self.push_scope();
        let (index_b, elem_b) = match second {
            Some(s) => (Some(first), s),
            None => (None, first),
        };
        let index = match index_b {
            Some(ast::Binding::Name(n)) => Some(self.new_local(&n.name, I64, LocalKind::Owning, false, n.span, None)),
            _ => None,
        };
        let mut prelude = vec![];
        let elem_local = match elem_b {
            ast::Binding::Tuple(items, s) if !is_mut => {
                let kind = self.element_kind(&elem);
                self.cur.loops += 1;
                let id = self.hidden_local("it", elem.clone(), kind, false, *s);
                self.cur.loops -= 1;
                let srcs = self.view_sources(&seq);
                self.cur.locals[id].sources = srcs;
                prelude = self.loop_tuple(items, *s, id, elem.clone());
                Some(id)
            }
            ast::Binding::Name(n) => {
                let kind = if self.is_owned(&elem) { LocalKind::View } else { LocalKind::Owning };
                let id = self.new_local(&n.name, elem, kind, is_mut, n.span, None);
                if is_mut {
                    self.cur.locals[id].by_ref = true;
                }
                let srcs = self.view_sources(&seq);
                self.cur.locals[id].sources = srcs;
                Some(id)
            }
            ast::Binding::Discard(_) => None,
            ast::Binding::Tuple(_, s) => {
                self.err(unsupported("tuple bindings in `for`", *s));
                None
            }
        };
        self.cur.loops += 1;
        let mut b = self.block(body);
        self.cur.loops -= 1;
        self.pop_scope();
        if !prelude.is_empty() {
            prelude.extend(b.stmts);
            b.stmts = prelude;
        }
        ir::Stmt::ForEach { index, elem: elem_local, by_ref: is_mut, seq, body: b }
    }

    /// A local the compiler introduces, invisible to the program.
    fn hidden_local(&mut self, hint: &str, ty: Ty, kind: LocalKind, mutable: bool, span: Span) -> usize {
        let c_name = unique_c_name(&mut self.cur, format!("_{}", hint), &format!("_{}", hint));
        let id = self.cur.locals.len();
        self.cur.locals.push(ir::Local { name: "_".into(), ty, c_name, kind, mutable, by_ref: false, decl: span, kw: None, sources: vec![] });
        self.cur.local_refs.push(vec![]);
        self.cur.local_loops.push(self.cur.loops);
        id
    }

    /// `for (a, b) in ...`: names for the parts of the tuple in local `src`, which stays where it is.
    fn loop_tuple(&mut self, items: &[ast::Binding], span: Span, src: usize, t: Ty) -> Vec<ir::Stmt> {
        let elems = match &t {
            Ty::Tuple(ts) if ts.len() == items.len() => ts.clone(),
            Ty::Poison => vec![Ty::Poison; items.len()],
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0101", format!("expected a tuple of {} values, found `{}`", items.len(), shown), span, "these values cannot be split this way"));
                vec![Ty::Poison; items.len()]
            }
        };
        let srcs = if self.cur.locals[src].kind == LocalKind::Owning && self.is_owned(&t) { vec![ViewSource::Owner(src)] } else { self.cur.locals[src].sources.clone() };
        let mut locals = vec![];
        for (b, et) in items.iter().zip(elems) {
            match b {
                ast::Binding::Name(n) => {
                    let kind = self.element_kind(&et);
                    let id = self.new_local(&n.name, et, kind, false, n.span, None);
                    self.cur.locals[id].sources = srcs.clone();
                    locals.push(Some(id));
                }
                ast::Binding::Discard(_) => locals.push(None),
                ast::Binding::Tuple(_, s) => {
                    self.err(unsupported("nested tuple bindings", *s));
                    locals.push(None);
                }
            }
        }
        let init = self.mk(K::Local(src), t, span);
        vec![ir::Stmt::LetTuple { locals, init, owning: false }]
    }

    /// The kind of a loop variable holding a value that stays inside what is iterated.
    fn element_kind(&self, t: &Ty) -> LocalKind {
        if self.is_owned(t) {
            LocalKind::View
        } else {
            LocalKind::Owning
        }
    }

    /// `for key, value in map` and `for item in set`.
    fn for_collection(&mut self, is_mut: bool, first: &ast::Binding, second: Option<&ast::Binding>, seq: ir::Expr, body: &ast::Block, span: Span) -> ir::Stmt {
        let (k, v) = match &seq.ty {
            Ty::Map(k, v) => ((**k).clone(), Some((**v).clone())),
            Ty::Set(e) => ((**e).clone(), None),
            _ => unreachable!(),
        };
        if is_mut {
            self.err(Diagnostic::new("E0207", "`for mut` needs a list or array", span, "change a map's values with `map[key] = value`"));
        }
        if v.is_none() && second.is_some() {
            self.err(Diagnostic::new("E0001", "a set gives one value per step", second.unwrap().span(), "remove this second name"));
        }
        let srcs = self.view_sources(&seq);
        self.push_scope();
        self.cur.loops += 1;
        let bind = |c: &mut Self, b: Option<&ast::Binding>, t: Ty| -> Option<usize> {
            match b {
                Some(ast::Binding::Name(n)) => {
                    let kind = c.element_kind(&t);
                    let id = c.new_local(&n.name, t, kind, false, n.span, None);
                    c.cur.locals[id].sources = srcs.clone();
                    Some(id)
                }
                Some(ast::Binding::Tuple(_, s)) => {
                    c.err(unsupported("tuple bindings in `for`", *s));
                    None
                }
                _ => None,
            }
        };
        let key = bind(self, Some(first), k);
        let value = match v {
            Some(v) => bind(self, second, v),
            None => None,
        };
        let b = self.block(body);
        self.cur.loops -= 1;
        self.pop_scope();
        let source = if value.is_some() || matches!(seq.ty, Ty::Map(..)) { ir::IterSource::MapKeys } else { ir::IterSource::SetItems };
        ir::Stmt::ForSource { source, first: key, second: value, seq, body: b }
    }

    /// `for x in chain`: a loop over the chain's source whose body runs each step, then the
    /// loop's own body. A `filter` that rejects a value continues with the next one.
    fn for_chain(&mut self, is_mut: bool, first: &ast::Binding, second: Option<&ast::Binding>, seq: ir::Expr, body: &ast::Block, span: Span) -> ir::Stmt {
        let K::Iter(l) = seq.kind else { unreachable!() };
        let l = *l;
        if is_mut {
            self.err(Diagnostic::new("E0207", "`for mut` needs a list or array", span, "an iterator's values cannot be modified"));
        }
        if let Some(s) = second {
            self.err(Diagnostic::new("E0001", "an iterator gives one value per step", s.span(), "add `.enumerate()` to the chain and bind a tuple, or remove this name"));
        }
        let elem_ty = match &l.source {
            ir::IterSource::Seq => match &l.seq.ty {
                Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => (**e).clone(),
                _ => Ty::Poison,
            },
            ir::IterSource::Split(_) | ir::IterSource::Lines => Ty::Str,
            ir::IterSource::Chars => Ty::Char,
            ir::IterSource::Bytes => Ty::Int(IntKind::U8),
            ir::IterSource::MapKeys | ir::IterSource::SetItems => match &l.seq.ty {
                Ty::Map(k, _) | Ty::Set(k) => (**k).clone(),
                _ => Ty::Poison,
            },
            ir::IterSource::MapValues => match &l.seq.ty {
                Ty::Map(_, v) => (**v).clone(),
                _ => Ty::Poison,
            },
            ir::IterSource::MapEntries => match &l.seq.ty {
                Ty::Map(k, v) => Ty::Tuple(vec![(**k).clone(), (**v).clone()]),
                _ => Ty::Poison,
            },
        };
        let mut l = l;
        let srcs = self.view_sources(&l.seq);
        let mut pre = vec![];
        // The counts of `take` and `skip` are worked out before the loop, and after what it goes
        // through: that gets a variable of its own when running it could be noticed.
        if l.counts().any(runs_code) && runs_code(&l.seq) {
            let owned = self.is_owned(&l.seq.ty) && self.category(&l.seq) == Cat::Owned;
            let kind = if owned || !self.is_owned(&l.seq.ty) { LocalKind::Owning } else { LocalKind::View };
            let (ty, span) = (l.seq.ty.clone(), l.seq.span);
            let id = self.hidden_local("seq", ty.clone(), kind, false, span);
            self.cur.locals[id].sources = srcs.clone();
            let place = self.mk(K::Local(id), ty, span);
            let init = std::mem::replace(&mut l.seq, place);
            let init = if owned { self.consume(init) } else { init };
            pre.push(ir::Stmt::Let { local: id, init });
        }
        let mut left = vec![];
        for stage in l.stages.iter_mut().filter(|s| s.kind.counts()) {
            let init = stage.body.take().unwrap();
            let id = self.hidden_local("left", I64, LocalKind::Owning, true, init.span);
            pre.push(ir::Stmt::Let { local: id, init });
            left.push(id);
        }
        let mut left = left.into_iter();
        self.push_scope();
        self.cur.loops += 1;
        let kind = self.element_kind(&elem_ty);
        let it = self.hidden_local("it", elem_ty.clone(), kind, false, l.seq.span);
        self.cur.locals[it].sources = srcs.clone();
        // A `take` that has had all its values ends the loop before the next one is worked out.
        let mut ends = vec![];
        let mut stmts = vec![];
        let mut cur = (it, elem_ty);
        let n = l.stages.len();
        let user_name = match first {
            ast::Binding::Name(n) => Some(n.clone()),
            _ => None,
        };
        let mut named = None;
        for (i, stage) in l.stages.into_iter().enumerate() {
            let cur_expr = self.mk(K::Local(cur.0), cur.1.clone(), l.seq.span);
            if let Some(p) = stage.param {
                stmts.push(ir::Stmt::Let { local: p, init: cur_expr.clone() });
            }
            match stage.kind {
                ir::StageKind::Map => {
                    let body = stage.body.unwrap();
                    let view = self.category(&body) != Cat::Owned || (is_view_type(&stage.ty) && !self.is_owned(&stage.ty));
                    let kind = if view && self.is_owned(&stage.ty) { LocalKind::View } else { LocalKind::Owning };
                    let sources = self.view_sources(&body);
                    let id = match (&user_name, i + 1 == n) {
                        (Some(u), true) => {
                            let id = self.new_local(&u.name, stage.ty.clone(), kind, false, u.span, None);
                            named = Some(id);
                            id
                        }
                        _ => self.hidden_local("map", stage.ty.clone(), kind, false, body.span),
                    };
                    self.cur.locals[id].sources = sources;
                    stmts.push(ir::Stmt::Let { local: id, init: body });
                    cur = (id, stage.ty);
                }
                ir::StageKind::Filter => {
                    let body = stage.body.unwrap();
                    let bspan = body.span;
                    let not = self.mk(K::Unary(ast::UnOp::Not, Box::new(body)), Ty::Bool, bspan);
                    stmts.push(ir::Stmt::If { cond: ir::Cond::Bool(not), then: ir::Block { stmts: vec![ir::Stmt::Continue] }, els: None });
                }
                ir::StageKind::Enumerate => {
                    self.cur.loops -= 1;
                    let counter = self.hidden_local("n", I64, LocalKind::Owning, true, l.seq.span);
                    self.cur.loops += 1;
                    pre.push(ir::Stmt::Let { local: counter, init: self.mk(K::Int(0), I64, l.seq.span) });
                    let kind = self.element_kind(&stage.ty);
                    let t = self.hidden_local("pair", stage.ty.clone(), kind, false, l.seq.span);
                    self.cur.locals[t].sources = self.cur.locals[cur.0].sources.clone();
                    let ce = self.mk(K::Local(counter), I64, l.seq.span);
                    let tuple = self.mk(K::Tuple(vec![ce.clone(), cur_expr]), stage.ty.clone(), l.seq.span);
                    stmts.push(ir::Stmt::Let { local: t, init: tuple });
                    let one = self.mk(K::Int(1), I64, l.seq.span);
                    stmts.push(ir::Stmt::Assign { place: ce, op: Some(BinOp::Add), value: one, span: l.seq.span });
                    cur = (t, stage.ty);
                }
                ir::StageKind::Take | ir::StageKind::Skip => {
                    let span = l.seq.span;
                    let count = self.mk(K::Local(left.next().unwrap()), I64, span);
                    let (zero, one) = (self.mk(K::Int(0), I64, span), self.mk(K::Int(1), I64, span));
                    let less = ir::Stmt::Assign { place: count.clone(), op: Some(BinOp::Sub), value: one, span };
                    let take = stage.kind == ir::StageKind::Take;
                    let test = self.mk(K::Binary(if take { BinOp::Le } else { BinOp::Gt }, Box::new(count), Box::new(zero)), Ty::Bool, span);
                    if take {
                        ends.push(ir::Stmt::If { cond: ir::Cond::Bool(test), then: ir::Block { stmts: vec![ir::Stmt::Break] }, els: None });
                        stmts.push(less);
                    } else {
                        stmts.push(ir::Stmt::If { cond: ir::Cond::Bool(test), then: ir::Block { stmts: vec![less, ir::Stmt::Continue] }, els: None });
                    }
                }
            }
        }
        if named.is_none() {
            match first {
                ast::Binding::Name(u) => {
                    let kind = self.cur.locals[cur.0].kind;
                    let kind = if kind == LocalKind::View || self.is_owned(&cur.1) { LocalKind::View } else { LocalKind::Owning };
                    let id = self.new_local(&u.name, cur.1.clone(), kind, false, u.span, None);
                    self.cur.locals[id].sources = if self.cur.locals[cur.0].kind == LocalKind::Owning && self.is_owned(&cur.1) {
                        vec![ViewSource::Owner(cur.0)]
                    } else {
                        self.cur.locals[cur.0].sources.clone()
                    };
                    let init = self.mk(K::Local(cur.0), cur.1.clone(), u.span);
                    stmts.push(ir::Stmt::Let { local: id, init });
                }
                ast::Binding::Tuple(items, s) => {
                    let st = self.loop_tuple(items, *s, cur.0, cur.1.clone());
                    stmts.extend(st);
                }
                ast::Binding::Discard(_) => {}
            }
        }
        let b = self.block(body);
        self.cur.loops -= 1;
        self.pop_scope();
        ends.extend(stmts);
        ends.extend(b.stmts);
        let body = ir::Block { stmts: ends };
        let lp = match l.source {
            ir::IterSource::Seq => ir::Stmt::ForEach { index: None, elem: Some(it), by_ref: false, seq: l.seq, body },
            source => ir::Stmt::ForSource { source, first: Some(it), second: None, seq: l.seq, body },
        };
        if pre.is_empty() {
            return lp;
        }
        pre.push(lp);
        ir::Stmt::Block(ir::Block { stmts: pre })
    }

    // ---------- moves and views ----------

    fn category(&self, e: &ir::Expr) -> Cat {
        match &e.kind {
            K::Local(id) => Cat::Place { root: *id, bare: true, indexed: false },
            // `make()!`: a temporary optional is nothing but its value, which can be taken.
            K::Unwrap(b) if self.category(b) == Cat::Owned => Cat::Owned,
            K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) => match self.category(b) {
                Cat::Place { root, indexed, .. } => Cat::Place { root, bare: false, indexed },
                _ => Cat::View,
            },
            K::Index(b, _) => match self.category(b) {
                Cat::Place { root, .. } => Cat::Place { root, bare: false, indexed: true },
                _ => Cat::View,
            },
            K::Coalesce(_, _, true) | K::Coerce(Coerce::StrView | Coerce::ListSlice | Coerce::ArraySlice | Coerce::Views, _) | K::SliceRange(..) => Cat::View,
            K::Call(f, _, _, _) if self.fns[*f].ret_ref => Cat::View,
            K::Coerce(Coerce::SharedDeref, _) | K::Deref(_) | K::Builtin(Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite, _) => Cat::View,
            // The slot of a value inside a map.
            K::Builtin(Builtin::MapSlot, args) => match self.category(&args[0].expr) {
                Cat::Place { root, .. } => Cat::Place { root, bare: false, indexed: true },
                _ => Cat::View,
            },
            // A value still inside the map.
            K::Builtin(Builtin::MapGet | Builtin::ListFirst | Builtin::ListLast, _) if self.is_owned(&e.ty) => Cat::View,
            K::Iter(l) if l.gives_view() && self.is_owned(&e.ty) => Cat::View,
            _ => Cat::Owned,
        }
    }

    /// Prepares a value for a position that takes ownership of it.
    fn consume(&mut self, e: ir::Expr) -> ir::Expr {
        if !self.is_owned(&e.ty) || e.ty.is_poison() {
            return e;
        }
        // A `fn` value that is kept with other modes owns the value it calls.
        if let K::Coerce(Coerce::FnModes(false), _) = &e.kind {
            let ir::Expr { kind: K::Coerce(_, inner), ty, span } = e else { unreachable!() };
            let inner = self.consume(*inner);
            return self.mk(K::Coerce(Coerce::FnModes(true), Box::new(inner)), ty, span);
        }
        if matches!(e.ty, Ty::Shared(..) | Ty::Weak(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_)) {
            // A handle stays usable: taking it copies it, unless this is the source's last use.
            let cat = self.category(&e);
            if cat == Cat::Owned {
                return e;
            }
            let may_move = match (&e.kind, cat) {
                (K::Local(id), Cat::Place { bare: true, .. }) => {
                    matches!(self.cur.locals[*id].kind, LocalKind::Owning | LocalKind::Param(ParamMode::Own))
                        && self.cur.local_loops.get(*id).copied().unwrap_or(0) == self.cur.loops
                }
                _ => false,
            };
            let (ty, span) = (e.ty.clone(), e.span);
            return self.mk(K::HandleCopy(Box::new(e), may_move), ty, span);
        }
        if let K::Deref(_) = e.kind {
            // Memory behind a raw pointer belongs to no variable: the value moves out of it,
            // which is left holding nothing (SPEC.md section 14).
            let (span, ty) = (e.span, e.ty.clone());
            return ir::Expr { kind: K::Move(Box::new(e)), ty, span };
        }
        match self.category(&e) {
            Cat::Owned => e,
            Cat::Place { root, indexed, .. } => {
                if let Some(owner) = self.drop_owner(&e, root) {
                    let text = self.text(e.span);
                    let shown = self.show(&owner);
                    let mut d = Diagnostic::new(
                        "E0310",
                        format!("`{}` cannot be moved out of `{}`, which has `drop`", text, shown),
                        e.span,
                        format!("`drop` needs the whole `{}` when it runs", shown),
                    );
                    if !self.uncopyable(&e.ty) {
                        let line = self.line_of(e.span);
                        d = d.suggestion(format!("move a copy: change `{}` to `{}` on line {}", text, self.src.with_suffix(e.span, ".copy()").0, line), self.src.with_suffix(e.span, ".copy()").1);
                    }
                    self.err(d);
                    return e;
                }
                let l = &self.cur.locals[root];
                let movable = matches!(l.kind, LocalKind::Owning | LocalKind::Param(ParamMode::Own)) || self.cur.takeable.contains(&root);
                if movable && !indexed {
                    let span = e.span;
                    let ty = e.ty.clone();
                    ir::Expr { kind: K::Move(Box::new(e)), ty, span }
                } else {
                    let text = self.text(e.span);
                    let why = if indexed {
                        "an element cannot be moved out of a list or array".to_string()
                    } else {
                        match l.kind {
                            LocalKind::Param(ParamMode::Read) => format!("`{}` is a read-only parameter, so its value belongs to the caller", l.name),
                            LocalKind::Param(ParamMode::Mut) => format!("`{}` is a `mut` parameter, so its value belongs to the caller", l.name),
                            LocalKind::Capture(_) => format!("`{}` belongs to the enclosing function; the closure only uses it", l.name),
                            _ => format!("`{}` is a view of data owned elsewhere", l.name),
                        }
                    };
                    let line = self.line_of(e.span);
                    let mut d = Diagnostic::new("E0303", format!("`{}` cannot be moved here", text), e.span, why);
                    if !self.uncopyable(&e.ty) {
                        d = d.suggestion(format!("make a copy: change `{}` to `{}` on line {}", text, self.src.with_suffix(e.span, ".copy()").0, line), self.src.with_suffix(e.span, ".copy()").1);
                    }
                    self.err(d);
                    e
                }
            }
            Cat::View => {
                let text = self.text(e.span);
                let line = self.line_of(e.span);
                let mut d = Diagnostic::new("E0303", format!("`{}` cannot be moved here", text), e.span, "this is a view of data owned elsewhere");
                if !self.uncopyable(&e.ty) {
                    d = d.suggestion(format!("make a copy: change `{}` to `{}` on line {}", text, self.src.with_suffix(e.span, ".copy()").0, line), self.src.with_suffix(e.span, ".copy()").1);
                }
                self.err(d);
                e
            }
        }
    }

    /// The type with `drop` that moving the place `e` (rooted at local `root`) would take a
    /// part out of: a field of such a value, or a binding of a `match` on one.
    fn drop_owner(&self, e: &ir::Expr, root: usize) -> Option<Ty> {
        let mut cur = e;
        loop {
            match &cur.kind {
                K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Coerce(Coerce::BoxDeref, b) => {
                    if matches!(cur.kind, K::Field(..)) && self.has_drop(&b.ty) {
                        return Some(b.ty.clone());
                    }
                    cur = b;
                }
                _ => break,
            }
        }
        self.cur.drop_parts.iter().find(|(id, _)| *id == root).map(|(_, t)| t.clone())
    }

    fn view_sources(&self, e: &ir::Expr) -> Vec<ViewSource> {
        let mut out = vec![];
        self.collect_sources(e, &mut out);
        out.sort_by_key(|s| match s {
            ViewSource::Param => 0,
            ViewSource::Static => 1,
            ViewSource::Owner(i) => 2 + *i,
            ViewSource::Temp => usize::MAX,
            ViewSource::Locked => usize::MAX - 1,
            ViewSource::SharedMut => usize::MAX - 2,
        });
        out.dedup();
        out
    }

    fn collect_sources(&self, e: &ir::Expr, out: &mut Vec<ViewSource>) {
        match &e.kind {
            K::Local(id) => {
                let l = &self.cur.locals[*id];
                match l.kind {
                    LocalKind::Param(ParamMode::Own) => out.push(ViewSource::Owner(*id)),
                    LocalKind::Param(_) => out.push(ViewSource::Param),
                    LocalKind::View | LocalKind::Capture(_) => out.extend(l.sources.iter().copied()),
                    LocalKind::Owning => {
                        if is_view_type(&l.ty) {
                            out.extend(l.sources.iter().copied())
                        } else {
                            out.push(ViewSource::Owner(*id))
                        }
                    }
                }
            }
            K::StrLit(_) => out.push(ViewSource::Static),
            // A slice of an array that is not in a variable: static data when it holds only
            // literals, otherwise a temporary.
            K::Coerce(Coerce::ArraySlice, b) if matches!(b.kind, K::Array(_)) => {
                if is_static_data(b) {
                    out.push(ViewSource::Static);
                } else {
                    out.push(ViewSource::Temp);
                    self.collect_sources(b, out);
                }
            }
            K::Coerce(Coerce::SharedDeref, b) if matches!(b.ty, Ty::Shared(_, true)) => {
                out.push(ViewSource::SharedMut);
                self.collect_sources(b, out);
            }
            K::Field(b, _)
            | K::TupleField(b, _)
            | K::ErrorMessage(b)
            | K::Index(b, _)
            | K::SliceRange(b, _, _, _)
            | K::Unwrap(b)
            | K::Coerce(_, b)
            | K::Move(b) => self.collect_sources(b, out),
            K::Coalesce(a, b, _) | K::If(_, a, b) => {
                self.collect_sources(a, out);
                self.collect_sources(b, out);
            }
            K::Match(m) => {
                for arm in &m.arms {
                    if let ir::ArmBody::Expr(x) = &arm.body {
                        self.collect_sources(x, out);
                    }
                }
            }
            K::Block(_, Some(tail)) => self.collect_sources(tail, out),
            K::Builtin(Builtin::MapGet | Builtin::MapSlot | Builtin::ListFirst | Builtin::ListLast, args) => self.collect_sources(&args[0].expr, out),
            K::Builtin(b, args) if b.is_text_part() => self.collect_sources(&args[0].expr, out),
            K::Builtin(Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite, _) => out.push(ViewSource::Locked),
            // The values of a chain come from what it iterates, unless a step made new ones.
            K::Iter(l) => {
                if l.stages.iter().all(|s| s.kind != ir::StageKind::Map) {
                    self.collect_sources(&l.seq, out);
                } else if self.is_owned(&e.ty) {
                    out.push(ViewSource::Temp);
                }
            }
            K::Call(f, _, args, _) => {
                if is_view_type(&e.ty) || self.fns[*f].ret_ref {
                    for a in args {
                        if a.mode != ParamMode::Own && (is_view_type(&a.expr.ty) || self.is_owned(&a.expr.ty)) {
                            self.collect_sources(&a.expr, out);
                        }
                    }
                }
            }
            K::Tuple(items) | K::Array(items) | K::ListLit(items) => {
                for i in items {
                    self.collect_sources(i, out);
                }
            }
            K::Interp(_) | K::StringLit(_) | K::Builtin(..) | K::StructLit(..) => {
                if self.is_owned(&e.ty) {
                    out.push(ViewSource::Temp)
                }
            }
            _ => {}
        }
    }

    /// A function returning `&T` must return a place inside data its caller passed in.
    fn check_returned_ref(&mut self, e: &ir::Expr) {
        if e.ty.is_poison() {
            return;
        }
        let is_ref_call = matches!(&e.kind, K::Call(f, _, _, _) if self.fns[*f].ret_ref);
        if !is_place(e) && !is_ref_call {
            let fname = self.cur.fn_name.clone();
            self.err(Diagnostic::new(
                "E0306",
                format!("`{}` returns a view, so it must return a value that one of its parameters refers to", fname),
                e.span,
                "this is a new value, not part of a parameter",
            ));
            return;
        }
        self.check_view_sources(e);
    }

    fn locked_view_error(&mut self, span: Span) {
        self.err(crate::moves::locked_view(span));
    }

    /// A binding, loop or `match` that keeps a view must not keep one into a locked value.
    fn no_locked_view(&mut self, e: &ir::Expr) -> bool {
        if self.view_sources(e).contains(&ViewSource::Locked) {
            self.locked_view_error(e.span);
            return false;
        }
        true
    }

    fn check_returned_view(&mut self, e: &ir::Expr) {
        if !is_view_type(&e.ty) {
            return;
        }
        self.check_view_sources(e);
    }

    fn check_view_sources(&mut self, e: &ir::Expr) {
        let fname = self.cur.fn_name.clone();
        for s in self.view_sources(e) {
            match s {
                ViewSource::Owner(id) => {
                    let l = self.cur.locals[id].clone();
                    self.err(
                        Diagnostic::new(
                            "E0304",
                            format!("cannot return a view of `{}`, which is freed when `{}` returns", l.name, fname),
                            e.span,
                            "this refers to a local value",
                        )
                        .related(l.decl, "owned by this function"),
                    );
                    return;
                }
                ViewSource::Locked => {
                    self.locked_view_error(e.span);
                    return;
                }
                ViewSource::Temp => {
                    self.err(Diagnostic::new(
                        "E0304",
                        "cannot return a view of a temporary value",
                        e.span,
                        format!("this value is freed when `{}` returns", fname),
                    ));
                    return;
                }
                ViewSource::SharedMut => {
                    self.err(Diagnostic::new(
                        "E0317",
                        format!("`{}` cannot return a view into a `shared mut` object", fname),
                        e.span,
                        "another handle may change the object while the caller uses the view; return a copy",
                    ));
                    return;
                }
                _ => {}
            }
        }
    }

    // ---------- expressions ----------

    fn mk(&self, kind: K, ty: Ty, span: Span) -> ir::Expr {
        ir::Expr { kind, ty, span }
    }

    pub fn expr_as(&mut self, e: &ast::Expr, target: &Ty) -> ir::Expr {
        let x = self.expr(e, Some(target));
        self.coerce(x, target)
    }

    fn can_coerce(&self, from: &Ty, to: &Ty) -> bool {
        if from == to || from.is_poison() || to.is_poison() || *from == Ty::Never {
            return true;
        }
        match (from, to) {
            (Ty::Boxed(a), Ty::Boxed(b)) if matches!(**b, Ty::Any(_)) => {
                let Ty::Any(i) = **b else { unreachable!() };
                !matches!(**a, Ty::Any(_)) && self.satisfies(a, Bound::Iface(i))
            }
            (Ty::Boxed(a), _) if matches!(**a, Ty::Any(_)) => false,
            (Ty::Shared(a, _), t) if !matches!(t, Ty::Shared(..) | Ty::Weak(..) | Ty::Option(_)) && self.can_coerce(a, t) => true,
            (Ty::String, Ty::Str) => true,
            // As in C, any pointer converts to `*void`, and `null` to any pointer.
            (Ty::Ptr(_), Ty::Ptr(v)) if **v == Ty::Void => true,
            (Ty::Ptr(n), Ty::Ptr(_) | Ty::CFn(..)) if **n == Ty::Never => true,
            (Ty::List(a), Ty::Slice(b)) | (Ty::Array(a, _), Ty::Slice(b)) => a == b,
            (Ty::Fn(a, r1, m1), Ty::Fn(b, r2, m2)) => a == b && r1 == r2 && m1.fits(*m2),
            (Ty::Boxed(a), t) if self.can_coerce(a, t) => true,
            (f, Ty::Option(inner)) => self.can_coerce(f, inner),
            (f, Ty::Result(v, e)) => self.can_coerce(f, v) || f == &**e,
            _ => false,
        }
    }

    /// An argument for a read-only `[str]` (or `[[T]]`) parameter given a `List<String>`,
    /// `[String]` or `[String; N]` (or lists of `List<T>`): a `String` and a `str` are laid out
    /// differently, so the call gets a temporary array of views of the elements. The list is
    /// viewed, and so frozen, while the call runs.
    fn element_views(&mut self, e: ir::Expr, target: &Ty) -> ir::Expr {
        let Ty::Slice(want) = target else { return e };
        let elem = match &e.ty {
            Ty::List(x) | Ty::Slice(x) | Ty::Array(x, _) => (**x).clone(),
            _ => return e,
        };
        let fits = match (&elem, &**want) {
            (Ty::String, Ty::Str) => true,
            (Ty::List(a), Ty::Slice(b)) => a == b,
            _ => false,
        };
        if !fits {
            return e;
        }
        let span = e.span;
        let slice = self.coerce(e, &Ty::Slice(Box::new(elem)));
        self.mk(K::Coerce(Coerce::Views, Box::new(slice)), target.clone(), span)
    }

    /// For a type error about `b.copy()` where `b` is a `Box<T>`: that the copy is a box, and how
    /// to copy just the value.
    fn box_copy_hint(&self, e: &ir::Expr) -> Option<String> {
        match (&e.kind, &e.ty) {
            (K::Builtin(Builtin::Copy, _), Ty::Boxed(inner)) if !matches!(**inner, Ty::Any(_)) => {
                Some(format!("`.copy()` of a box gives a box; `const v: {} = b.copy()` copies just the value", self.show(inner)))
            }
            _ => None,
        }
    }

    fn coerce(&mut self, e: ir::Expr, target: &Ty) -> ir::Expr {
        if e.ty == *target || e.ty.is_poison() || target.is_poison() || e.ty == Ty::Never {
            return e;
        }
        let span = e.span;
        if let Ty::Iter(_) = e.ty {
            self.unfinished_iter(span);
            return ir::Expr::poison(span);
        }
        if let (Ty::Boxed(a), Ty::Boxed(b)) = (&e.ty, target) {
            if let Ty::Any(i) = **b {
                if !matches!(**a, Ty::Any(_)) {
                    if self.satisfies(a, Bound::Iface(i)) {
                        // A `Box<any I>` can be copied, which copies what it holds.
                        if self.uncopyable(a) {
                            let (tn, iname) = (self.show(a), self.ifaces[i].name.clone());
                            let d = match self.no_copy(a) {
                                Some(NoCopy::Drop(d)) => Diagnostic::new("E0311", format!("`{}` cannot be boxed as `any {}` because `{}` has `drop`", tn, iname, d), span, format!("a `Box<any {}>` can be copied, and what it holds cannot", iname)),
                                _ => Diagnostic::new(
                                    "E0138",
                                    format!("`{}` cannot be boxed as `any {}` because it holds a closure or a task", tn, iname),
                                    span,
                                    format!("a `Box<any {}>` can be copied, and what it holds cannot", iname),
                                ),
                            };
                            self.err(d);
                            return ir::Expr::poison(span);
                        }
                        let x = self.consume(e);
                        return self.mk(K::Coerce(Coerce::ToAny(i), Box::new(x)), target.clone(), span);
                    }
                    let tn = self.show(a);
                    let iname = self.ifaces[i].name.clone();
                    let d = Diagnostic::new("E0130", format!("`{}` does not implement `{}`", tn, iname), span, format!("`Box<any {}>` needs a type that lists `implements {}`", iname, iname));
                    let d = self.say_implements(d, a, i);
                    self.err(d);
                    return ir::Expr::poison(span);
                }
            }
        }
        match (&e.ty.clone(), target) {
            (Ty::Boxed(a), _) if matches!(**a, Ty::Any(_)) => {}
            (Ty::Shared(a, _), t) if !matches!(t, Ty::Shared(..) | Ty::Weak(..) | Ty::Option(_)) && self.can_coerce(a, t) => {
                let inner = self.mk(K::Coerce(Coerce::SharedDeref, Box::new(e)), (**a).clone(), span);
                return self.coerce(inner, t);
            }
            (Ty::String, Ty::Str) => return self.mk(K::Coerce(Coerce::StrView, Box::new(e)), Ty::Str, span),
            (Ty::List(a), Ty::Slice(b)) if a == b => return self.mk(K::Coerce(Coerce::ListSlice, Box::new(e)), target.clone(), span),
            (Ty::Ptr(_), Ty::Ptr(v)) if **v == Ty::Void => return self.mk(K::Cast(Box::new(e)), target.clone(), span),
            (Ty::Ptr(n), Ty::Ptr(_) | Ty::CFn(..)) if **n == Ty::Never => return ir::Expr { ty: target.clone(), ..e },
            (Ty::Fn(..), Ty::CFn(..)) => {
                // A `fn` value that is neither a named function nor a closure literal: it may
                // carry captured data, which a C function pointer cannot.
                self.err(Diagnostic::new(
                    "E0607",
                    "this `fn` value cannot be a C function pointer",
                    span,
                    "write the function's name, or a closure that captures nothing, where the `extern fn` is expected",
                ));
                return ir::Expr::poison(span);
            }
            (Ty::Array(a, _), Ty::Slice(b)) if a == b => return self.mk(K::Coerce(Coerce::ArraySlice, Box::new(e)), target.clone(), span),
            // A function with fewer rights than the type gives: one that changes and keeps
            // nothing may be given a value to change or to keep.
            (Ty::Fn(a, r1, m1), Ty::Fn(b, r2, m2)) if a == b && r1 == r2 => {
                if m1.fits(*m2) {
                    return self.mk(K::Coerce(Coerce::FnModes(false), Box::new(e)), target.clone(), span);
                }
                let k = (0..a.len()).find(|&k| m1.get(k) != m2.get(k) && m1.get(k) != ParamMode::Read).unwrap_or(0);
                let (found, want) = (self.show(&e.ty), self.show(target));
                let has = if m1.get(k) == ParamMode::Mut { "changes" } else { "keeps" };
                let given = match m2.get(k) {
                    ParamMode::Read => "lends it read-only",
                    ParamMode::Mut => "lends it to be changed, not kept",
                    ParamMode::Own => "gives it to keep, not to change in the caller's place",
                };
                self.err(Diagnostic::new(
                    "E0215",
                    format!("expected `{}`, found `{}`", want, found),
                    span,
                    format!("this function {} its argument {}, but the type expected {}", has, k + 1, given),
                ));
                return ir::Expr::poison(span);
            }
            (Ty::Boxed(a), t) if self.can_coerce(a, t) => {
                // A box's copy used where its value is wanted: copy just the value.
                if let K::Builtin(Builtin::Copy, args) = &e.kind {
                    let src = args[0].expr.clone();
                    let sspan = src.span;
                    let inner = self.mk(K::Coerce(Coerce::BoxDeref, Box::new(src)), (**a).clone(), sspan);
                    let copy = self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: inner, mode: ParamMode::Read }]), (**a).clone(), span);
                    return self.coerce(copy, t);
                }
                let inner = self.mk(K::Coerce(Coerce::BoxDeref, Box::new(e)), (**a).clone(), span);
                return self.coerce(inner, t);
            }
            (f, Ty::Option(inner)) if self.can_coerce(f, inner) => {
                let x = self.coerce(e, inner);
                let x = self.consume(x);
                return self.mk(K::Coerce(Coerce::Some, Box::new(x)), target.clone(), span);
            }
            (f, Ty::Result(v, err)) => {
                if self.can_coerce(f, v) {
                    if v == err {
                        let shown = self.show(f);
                        self.err(Diagnostic::new(
                            "E0116",
                            format!("cannot tell whether this `{}` is a success or an error", shown),
                            span,
                            "write `Ok(...)` or `Err(...)`",
                        ));
                        return e;
                    }
                    let x = self.coerce(e, v);
                    let x = self.consume(x);
                    return self.mk(K::Coerce(Coerce::Ok, Box::new(x)), target.clone(), span);
                }
                if f == &**err {
                    let x = self.consume(e);
                    return self.mk(K::Coerce(Coerce::Err, Box::new(x)), target.clone(), span);
                }
            }
            _ => {}
        }
        let found = self.show(&e.ty);
        let want = self.show(target);
        let text = self.text(span);
        if let Ty::Result(v, _) = &e.ty {
            if self.can_coerce(v, target) {
                let mut d = Diagnostic::new("E0118", format!("expected `{}`, found `{}`", want, found), span, format!("{} `{}` is needed here", article(&want), want));
                if let K::Call(fid, _, _, _) = &e.kind {
                    if let Some(rs) = self.fns[*fid].ret_span {
                        let fname = self.fns[*fid].name.clone();
                        d = d.related(rs, format!("`{}` can fail, so it returns `{}`", fname, found));
                    }
                }
                if self.can_propagate(&e.ty) {
                    d = d.suggestion(format!("pass the error to the caller: {}", self.add_after(span, "?")), self.src.with_suffix(span, "?").1);
                }
                if let Some(fb) = fallback_literal(target) {
                    d = d.suggestion(format!("use a fallback value: add ` ?? {}` after `{}`", fb, text), vec![edit(Span::empty_at(span.hi), format!(" ?? {}", fb))]);
                }
                self.err(d);
                return ir::Expr::poison(span);
            }
        }
        if let Ty::Option(v) = &e.ty {
            if self.can_coerce(v, target) {
                let mut d = Diagnostic::new("E0125", format!("expected `{}`, found `{}`", want, found), span, format!("{} `{}` is needed here, and this may be `None`", article(&want), want));
                if let Some(fb) = fallback_literal(target) {
                    d = d.suggestion(format!("use a fallback value: add ` ?? {}` after `{}`", fb, text), vec![edit(Span::empty_at(span.hi), format!(" ?? {}", fb))]);
                }
                if self.can_propagate(&e.ty) {
                    d = d.suggestion(format!("return `None` early: {}", self.add_after(span, "?")), self.src.with_suffix(span, "?").1);
                }
                self.err(d);
                return ir::Expr::poison(span);
            }
        }
        let mut d = Diagnostic::new("E0101", format!("expected `{}`, found `{}`", want, found), span, format!("{} `{}` is needed here", article(&want), want));
        if matches!(e.kind, K::Null) && matches!(target, Ty::Option(_)) {
            // `null` is C's null pointer; an optional with no value is `None`.
            d = Diagnostic::new("E0101", format!("expected `{}`, found `null`", want), span, "`null` is a C pointer; an optional with no value is `None`");
            d = d.suggestion(format!("change `null` to `None` on line {}", self.line_of(span)), vec![edit(span, "None")]);
        } else if e.ty.is_numeric() && target.is_numeric() {
            let to = format!(" as {}", want);
            d = d.suggestion(format!("convert the value: {}", self.add_after(span, &to)), self.src.with_suffix(span, &to).1);
        } else if e.ty == Ty::Str && *target == Ty::String {
            d = d.suggestion(format!("make an owned copy: {}", self.add_after(span, ".copy()")), self.src.with_suffix(span, ".copy()").1);
        }
        if *target == Ty::Bool {
            d = self.say_condition(d, &e.ty, span);
        }
        if let Some(h) = self.box_copy_hint(&e) {
            d = d.related(span, format!("this is {} `{}`: {}", article(&found), found, h));
        }
        self.err(d);
        ir::Expr::poison(span)
    }

    /// Checks two operands that must have the same type, letting a literal take the other side's type.
    fn unify_pair(&mut self, l: &ast::Expr, r: &ast::Expr, exp: Option<&Ty>) -> (ir::Expr, ir::Expr) {
        self.unify_operands(l, r, exp, false)
    }

    /// The two sides of a binary operator or of a comparison. A literal takes its type from
    /// the other side, whichever side it is on: `1 == x`, and `(1, "a") == pair` with
    /// `pair: (u8, String)`. With `unbox`, an operand that is a `Box<T>` stands for the `T`
    /// inside it, as operators read the value: `b + 1`, `b < c`, `0 == b`.
    fn unify_operands(&mut self, l: &ast::Expr, r: &ast::Expr, exp: Option<&Ty>, unbox: bool) -> (ir::Expr, ir::Expr) {
        let literal = |e: &ast::Expr| is_untyped_literal(e) || is_compound_literal(e);
        // A bare member, as in `Sending == state`, is found in the other side's type.
        let (lm, rm) = (self.bare_member(l), self.bare_member(r));
        if (literal(l) && !literal(r) || lm && !rm) && !(lm && literal(r)) {
            let re = self.expr(r, exp);
            let re = if unbox { self.unbox(re) } else { re };
            let le = self.expr(l, Some(&re.ty.clone()));
            (le, re)
        } else {
            let le = self.expr(l, exp);
            let was_box = matches!(&le.ty, Ty::Boxed(i) if !matches!(**i, Ty::Any(_)));
            let le = if unbox { self.unbox(le) } else { le };
            let lt = le.ty.clone();
            // After a box, only a literal takes its type from the left. Anything else is
            // checked on its own: an `if` or `match` that gives boxes must not be asked for the
            // values inside them, which would take each out of a temporary box.
            let re = if unbox && was_box && !literal(r) { self.expr(r, None) } else { self.expr(r, Some(&lt)) };
            let re = if unbox { self.unbox(re) } else { re };
            (le, re)
        }
    }

    /// The value inside a `Box<T>` (or a box of a box), for an operator; anything else as it is.
    fn unbox(&mut self, mut e: ir::Expr) -> ir::Expr {
        while let Ty::Boxed(inner) = &e.ty {
            if matches!(**inner, Ty::Any(_)) {
                break;
            }
            let t = (**inner).clone();
            let span = e.span;
            e = self.mk(K::Coerce(Coerce::BoxDeref, Box::new(e)), t, span);
        }
        e
    }

    pub fn expr(&mut self, e: &ast::Expr, exp: Option<&Ty>) -> ir::Expr {
        // The blocks inside an expression of a children block are ordinary blocks.
        if !self.cur.kids_active {
            return self.expr_kind(e, exp);
        }
        self.cur.kids_active = false;
        let v = self.expr_kind(e, exp);
        self.cur.kids_active = true;
        v
    }

    fn expr_kind(&mut self, e: &ast::Expr, exp: Option<&Ty>) -> ir::Expr {
        let span = e.span;
        match &e.kind {
            ast::ExprKind::Int(text) => self.int_literal(text, false, span, exp),
            ast::ExprKind::Float(text) => {
                let ty = match exp.map(literal_target) {
                    Some(Ty::F32) => Ty::F32,
                    _ => Ty::F64,
                };
                if let Some(t) = exp.map(literal_target) {
                    if t.is_int() {
                        let shown = self.show(t);
                        self.err(Diagnostic::new("E0101", format!("expected `{}`, found a floating-point number", shown), span, format!("{} `{}` is needed here", article(&shown), shown)));
                        return ir::Expr::poison(span);
                    }
                }
                let clean: String = text.chars().filter(|c| *c != '_').collect();
                // A literal that does not fit is refused (SPEC.md section 3), not made infinite.
                let fits = match ty {
                    Ty::F32 => clean.parse::<f32>().map(|v| v.is_finite()).unwrap_or(false),
                    _ => clean.parse::<f64>().map(|v| v.is_finite()).unwrap_or(false),
                };
                if !fits {
                    let name = if ty == Ty::F32 { "f32" } else { "f64" };
                    let max = if ty == Ty::F32 { "3.4e38" } else { "1.8e308" };
                    self.err(Diagnostic::new("E0105", format!("`{}` does not fit in `{}`", text, name), span, format!("`{}` holds numbers up to about {}", name, max)));
                    return ir::Expr::poison(span);
                }
                self.mk(K::Float(clean), ty, span)
            }
            ast::ExprKind::Bool(b) => self.mk(K::Bool(*b), Ty::Bool, span),
            ast::ExprKind::Char(c) => {
                if let Some(Ty::Int(IntKind::U8)) = exp.map(literal_target) {
                    if *c < 128 {
                        return self.mk(K::Int(*c as i128), Ty::Int(IntKind::U8), span);
                    }
                }
                self.mk(K::Char(*c), Ty::Char, span)
            }
            ast::ExprKind::Str(parts) => self.string_literal(parts, span, exp),
            ast::ExprKind::Name(id) => self.name(id, exp),
            ast::ExprKind::TypePath { name, .. } => {
                self.err(Diagnostic::new("E0101", format!("`{}` is a type, not a value", self.text(span)), span, "call one of its functions, as in `List<i64>.new()`").related(name.span, "this type"));
                ir::Expr::poison(span)
            }
            ast::ExprKind::Placeholder => self.placeholder.take().unwrap_or_else(|| ir::Expr::poison(span)),
            // `a?.b.c()`: the first `?` in the chain decides whether the rest runs.
            ast::ExprKind::Field(..) | ast::ExprKind::Call { .. } | ast::ExprKind::Index(..) | ast::ExprKind::TupleField(..) if chain_try(e).is_some() => {
                let t = chain_try(e).unwrap();
                let ast::ExprKind::Try(inner) = &t.kind else { unreachable!() };
                let (inner, tspan) = ((**inner).clone(), t.span);
                let whole = e.clone();
                self.chain(&inner, tspan, span, move |p| replace_node(&whole, tspan, p).kind)
            }
            ast::ExprKind::Field(base, name) => match self.forwarded_event(base, name, span, exp) {
                Some(f) => f,
                None => self.field(base, name, span, exp),
            },
            ast::ExprKind::TupleField(base, n, nspan) => {
                let b = self.expr(base, None);
                let b = self.auto_deref(b);
                match &b.ty {
                    Ty::Tuple(ts) if (*n as usize) < ts.len() => {
                        let t = ts[*n as usize].clone();
                        self.mk(K::TupleField(Box::new(b), *n as usize), t, span)
                    }
                    Ty::Poison => ir::Expr::poison(span),
                    other => {
                        let shown = self.show(other);
                        self.err(Diagnostic::new("E0103", format!("`{}` has no field `{}`", shown, n), *nspan, "unknown field"));
                        ir::Expr::poison(span)
                    }
                }
            }
            ast::ExprKind::Index(base, idx) => self.index(base, idx, span),
            ast::ExprKind::Call { callee, args } => self.call(callee, args, span, exp),
            ast::ExprKind::Unary(op, x) => self.unary(*op, x, span, exp),
            ast::ExprKind::Binary(op, l, r) => self.binary(*op, l, r, span, exp),
            ast::ExprKind::As(x, t) => self.cast(x, t, span),
            ast::ExprKind::Range { lo, hi, .. } => {
                let (l, h) = self.unify_pair(lo, hi, None);
                if !l.ty.is_int() && !l.ty.is_poison() {
                    let shown = self.show(&l.ty);
                    self.err(Diagnostic::new("E0101", format!("a range needs integers, found `{}`", shown), lo.span, "not an integer"));
                }
                let t = l.ty.clone();
                let h = self.coerce(h, &t);
                self.mk(K::Range(Box::new(l), Box::new(h)), Ty::Range(Box::new(t)), span)
            }
            ast::ExprKind::Try(x) => self.try_expr(x, span),
            ast::ExprKind::Unwrap(x) => {
                let v = self.expr(x, exp.map(|t| Ty::Option(Box::new(t.clone()))).as_ref());
                match &v.ty {
                    Ty::Option(inner) => {
                        let t = (**inner).clone();
                        self.mk(K::Unwrap(Box::new(v)), t, span)
                    }
                    Ty::Poison => ir::Expr::poison(span),
                    other => {
                        let shown = self.show(other);
                        self.err(Diagnostic::new("E0101", format!("`!` needs an optional value, found `{}`", shown), span, "this always has a value"));
                        ir::Expr::poison(span)
                    }
                }
            }
            ast::ExprKind::If(ifx) => self.if_value(ifx, span, exp),
            ast::ExprKind::Match(m) => {
                let (m, keep) = self.check_match(m, Some(exp), span);
                let ty = m.ty.clone();
                let value = self.mk(K::Match(Box::new(m)), ty.clone(), span);
                match keep {
                    Some(keep) => self.mk(K::Block(Box::new(ir::Block { stmts: vec![keep] }), Some(Box::new(value))), ty, span),
                    None => value,
                }
            }
            ast::ExprKind::StructLit { ty, fields } => self.struct_lit(ty, fields, span, exp),
            ast::ExprKind::CStr(text) => self.mk(K::CStr(text.clone()), Ty::Ptr(Box::new(Ty::Int(IntKind::U8))), span),
            ast::ExprKind::Null => {
                let t = match exp {
                    Some(t @ (Ty::Ptr(_) | Ty::CFn(..))) => t.clone(),
                    _ => Ty::Ptr(Box::new(Ty::Never)),
                };
                self.mk(K::Null, t, span)
            }
            ast::ExprKind::AddrOf(x) => {
                self.need_unsafe("taking an address with `&`", span);
                let v = self.expr(x, None);
                if v.ty.is_poison() {
                    return ir::Expr::poison(span);
                }
                if !is_place(&v) {
                    self.err(Diagnostic::new("E0205", "only a variable, a field or an element has an address", x.span, "this is a temporary value"));
                    return ir::Expr::poison(span);
                }
                let t = Ty::Ptr(Box::new(v.ty.clone()));
                self.mk(K::AddrOf(Box::new(v)), t, span)
            }
            ast::ExprKind::Deref(x) => {
                let v = self.expr(x, None);
                // `b.*` is the value inside a box, and needs no `unsafe`.
                if let Ty::Boxed(inner) = &v.ty {
                    if matches!(**inner, Ty::Any(_)) {
                        let shown = self.show(&v.ty);
                        self.err(Diagnostic::new("E0104", format!("`.*` cannot reach inside a `{}`", shown), x.span, "what it holds is reached only through its methods"));
                        return ir::Expr::poison(span);
                    }
                    let t = (**inner).clone();
                    return self.mk(K::Coerce(Coerce::BoxDeref, Box::new(v)), t, span);
                }
                if !v.ty.is_poison() && !matches!(v.ty, Ty::Ptr(_)) {
                    let shown = self.show(&v.ty);
                    self.err(Diagnostic::new("E0104", format!("`.*` needs a pointer or a box, found `{}`", shown), x.span, "only raw pointers and boxes are dereferenced with `.*`"));
                    return ir::Expr::poison(span);
                }
                self.need_unsafe("`.*`", span);
                match v.ty.clone() {
                    Ty::Ptr(t) => self.mk(K::Deref(Box::new(v)), *t, span),
                    Ty::Poison => ir::Expr::poison(span),
                    other => {
                        let shown = self.show(&other);
                        self.err(Diagnostic::new("E0104", format!("`.*` needs a pointer, found `{}`", shown), x.span, "only raw pointers and boxes are dereferenced with `.*`"));
                        ir::Expr::poison(span)
                    }
                }
            }
            ast::ExprKind::GenericField(_, name, _) => {
                self.err(Diagnostic::new("E0001", format!("`{}` with type arguments must be called", name.name), span, "add the arguments, as in `arena.alloc<T>(count)`"));
                ir::Expr::poison(span)
            }
            ast::ExprKind::Jump(s) => {
                let mut stmts = vec![];
                self.stmt(s, &mut stmts);
                self.mk(K::Block(Box::new(ir::Block { stmts }), None), Ty::Never, span)
            }
            ast::ExprKind::CollectionLit { ty, entries } => {
                let t = match &ty.kind {
                    ast::ExprKind::TypePath { name, args } => self.resolve_type(&ast::TypeExpr::Named { name: name.clone(), args: args.clone(), span: ty.span }),
                    ast::ExprKind::Name(n) if (n.name == "Map" || n.name == "Set") && exp.map(|e| matches!(e, Ty::Map(..) | Ty::Set(_))).unwrap_or(false) => exp.unwrap().clone(),
                    ast::ExprKind::Name(n) if matches!(self.globals.get(&n.name), Some(Sym::Alias(_))) => self.type_of_name(ty).unwrap_or(Ty::Poison),
                    _ => {
                        self.err(Diagnostic::new("E0101", format!("`{}` is not a map or set type", self.text(ty.span)), ty.span, "write the type in full, as in `Map<String, i64> { \"a\": 1 }`"));
                        for (k, v) in entries {
                            self.expr(k, None);
                            if let Some(v) = v {
                                self.expr(v, None);
                            }
                        }
                        return ir::Expr::poison(span);
                    }
                };
                let refs: Vec<(&ast::Expr, Option<&ast::Expr>)> = entries.iter().map(|(k, v)| (k, v.as_ref())).collect();
                self.map_literal(t, &refs, span)
            }
            ast::ExprKind::List(items) => self.list_literal(items, span, exp),
            ast::ExprKind::Tuple(items) => {
                let exp_elems = match exp.map(literal_target) {
                    Some(Ty::Tuple(ts)) if ts.len() == items.len() => Some(ts.clone()),
                    _ => None,
                };
                let mut out = vec![];
                let mut tys = vec![];
                for (i, it) in items.iter().enumerate() {
                    let x = match &exp_elems {
                        Some(ts) => self.expr_as(it, &ts[i]),
                        None => self.expr(it, None),
                    };
                    let x = self.consume(x);
                    tys.push(x.ty.clone());
                    out.push(x);
                }
                self.mk(K::Tuple(out), Ty::Tuple(tys), span)
            }
            ast::ExprKind::Closure { params, body, trailing } => match exp {
                // A closure where a C function pointer is expected: checked as a `fn` of the
                // same signature, then made one if it captures nothing.
                Some(Ty::CFn(ps, r)) => {
                    let fty = Ty::Fn(ps.clone(), r.clone(), Modes::READ);
                    // Checked as borrowed, so that capturing anything is the one error.
                    self.borrow_closure = true;
                    let c = self.closure(params, body, *trailing, span, Some(&fty));
                    self.closure_to_c_fn(c)
                }
                _ => self.closure(params, body, *trailing, span, exp),
            },
            ast::ExprKind::AsyncClosure(c) => match &c.kind {
                ast::ExprKind::Closure { params, body, .. } => self.async_closure(params, body, span, exp),
                _ => ir::Expr::poison(span),
            },
            ast::ExprKind::Handle { weak: false, mutable, value } => {
                let inner_exp = match exp.map(literal_target) {
                    Some(Ty::Shared(t, _)) => Some((**t).clone()),
                    _ => None,
                };
                let v = match &inner_exp {
                    Some(t) => self.expr_as(value, t),
                    None => self.expr(value, None),
                };
                if v.ty == Ty::Void {
                    self.err(Diagnostic::new("E0101", "this expression has no value to share", value.span, "it returns `void`"));
                    return ir::Expr::poison(span);
                }
                if is_view_type(&v.ty) {
                    let shown = self.show(&v.ty);
                    self.err(Diagnostic::new("E0302", format!("a `shared` value cannot hold the view type `{}`", shown), value.span, "make an owned copy with `.copy()`"));
                }
                let v = self.consume(v);
                let t = Ty::Shared(Box::new(v.ty.clone()), *mutable);
                self.mk(K::SharedNew(Box::new(v)), t, span)
            }
            ast::ExprKind::Await(x) => self.await_expr(x, span, exp),
            ast::ExprKind::Handle { weak: true, value, .. } => {
                let h = self.expr(value, None);
                match h.ty.clone() {
                    Ty::Shared(t, m) => self.mk(K::WeakNew(Box::new(h)), Ty::Weak(t, m), span),
                    Ty::Poison => ir::Expr::poison(span),
                    other => {
                        let shown = self.show(&other);
                        self.err(Diagnostic::new("E0101", format!("`weak` needs a `shared` handle, found `{}`", shown), value.span, "create the object with `shared` first"));
                        ir::Expr::poison(span)
                    }
                }
            }
            ast::ExprKind::Paren(x) => {
                let mut v = self.expr(x, exp);
                if !matches!(v.kind, K::Call(..)) {
                    v.span = span;
                }
                v
            }
        }
    }

    fn int_literal(&mut self, text: &str, neg: bool, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let Some(v) = parse_int_literal(text) else {
            self.err(Diagnostic::new("E0105", format!("`{}` is too large for any integer type", text), span, "out of range"));
            return ir::Expr::poison(span);
        };
        let value: i128 = if neg { -(v as i128) } else { v as i128 };
        let target = exp.map(literal_target).cloned();
        let kind = match &target {
            Some(Ty::Int(k)) => *k,
            // Where a float is expected, an integer literal is a literal of that type
            // (SPEC.md section 4): `gap: 12`, `x * 2`. Not a conversion: it must be exact.
            Some(t @ (Ty::F32 | Ty::F64)) => {
                let exact = match t {
                    Ty::F32 => (value as f32) as i128 == value,
                    _ => (value as f64) as i128 == value,
                };
                if !exact {
                    let shown = self.show(t);
                    let (bits, limit) = if *t == Ty::F32 { (24, "16777216") } else { (53, "9007199254740992") };
                    let written = format!("{}{}", if neg { "-" } else { "" }, text);
                    let near = if *t == Ty::F32 { format!("{}", (value as f32) as i128) } else { format!("{}", (value as f64) as i128) };
                    self.err(
                        Diagnostic::new("E0105", format!("`{}` cannot be held exactly in `{}`", written, shown), span, format!("`{}` would hold {} instead", shown, near))
                            .suggestion(
                                format!("`{}` holds every integer up to {} (2^{}) exactly; to take the nearest value, write `{}.0`", shown, limit, bits, text),
                                vec![edit(Span::empty_at(span.hi), ".0")],
                            ),
                    );
                    return ir::Expr::poison(span);
                }
                let lit = format!("{}{}.0", if neg { "-" } else { "" }, v);
                return self.mk(K::Float(lit), t.clone(), span);
            }
            _ => IntKind::I64,
        };
        if value < kind.min() || value > kind.max() {
            let shown = format!("{}{}", if neg { "-" } else { "" }, text);
            self.err(Diagnostic::new(
                "E0105",
                format!("`{}` does not fit in `{}`", shown, kind.name()),
                span,
                format!("`{}` holds {} to {}", kind.name(), kind.min(), kind.max()),
            ));
            return ir::Expr::poison(span);
        }
        self.mk(K::Int(value), Ty::Int(kind), span)
    }

    /// `"\\d{4}"` puts the number 4 in the text, which is rarely what was meant: a regular
    /// expression or a template written in a string needs its braces escaped. W0001, with
    /// the escaped braces as the fix.
    fn literal_interpolation(&mut self, x: &ast::Expr) {
        let text = &self.src.text;
        let bytes = text.as_bytes();
        let mut open = x.span.lo as usize;
        while open > 0 && bytes[open - 1] == b' ' {
            open -= 1;
        }
        let mut close = x.span.hi as usize;
        while close < bytes.len() && bytes[close] == b' ' {
            close += 1;
        }
        if open == 0 || bytes[open - 1] != b'{' || close >= bytes.len() || bytes[close] != b'}' {
            return;
        }
        let open = open - 1;
        let whole = &text[open..close + 1];
        let inner = text[x.span.lo as usize..x.span.hi as usize].to_string();
        let escaped = format!("\\{{{}\\}}", &text[open + 1..close]);
        let span = Span { lo: open as u32, hi: close as u32 + 1 };
        let d = Diagnostic::warning("W0001", format!("`{}` puts the number {} in the text, not the braces", whole, inner), span, "an interpolation of a number")
            .fix(
                format!("write the braces: change `{}` to `{}`", whole, escaped),
                vec![edit(Span { lo: open as u32, hi: open as u32 + 1 }, "\\{"), edit(Span { lo: close as u32, hi: close as u32 + 1 }, "\\}")],
            );
        self.warn(d);
    }

    /// A release build leaves `assert` out, condition and all (SPEC.md section 7), so a
    /// condition that changes something makes the two builds do different things: a call
    /// given a place as `mut` (a mutating method included) or an `await`. W0005, with the
    /// condition moved into a `const` before the `assert` as the fix. A `test` function always
    /// runs in a debug build, so its `assert`s do not warn.
    fn assert_effects(&mut self, c: &ir::Expr, cond: Span, span: Span) {
        if self.cur.in_test {
            return;
        }
        let mut found: Option<(Span, &'static str)> = None;
        ir::walk_expr(c, &mut |e| {
            if found.is_some() {
                return;
            }
            let args = match &e.kind {
                K::Call(_, _, a, _) | K::IfaceCall(_, a, _) | K::DynCall(_, _, a, _) | K::Builtin(_, a) | K::CCall(_, a) => a,
                K::Await(_) => {
                    found = Some((e.span, "an `await`"));
                    return;
                }
                _ => return,
            };
            let changes = args.iter().any(|a| {
                a.mode == ParamMode::Mut
                    && !matches!(a.expr.kind, K::Call(..) | K::IfaceCall(..) | K::DynCall(..) | K::Builtin(..) | K::CCall(..) | K::StructLit(..) | K::ListLit(..) | K::Hoisted(..))
            });
            if changes {
                found = Some((e.span, "a call that changes its `mut` argument"));
            }
        });
        let Some((at, what)) = found else { return };
        let text = &self.src.text;
        // Only the assert's own file: the combined text holds other modules too, more of them in
        // an editor than in `uni check`, and the fix must name the same variable in both.
        let file = &self.src.files[self.src.file_index(span.lo)];
        let own = &text[file.base..file.base + file.len];
        let used = |name: &str| {
            let text = own;
            text.match_indices(name).any(|(i, _)| {
                let before = text[..i].chars().next_back().is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
                let after = text[i + name.len()..].chars().next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
                !before && !after
            })
        };
        let name = match self.assert_names.iter().find(|(at, _)| *at == span.lo) {
            Some((_, name)) => name.clone(),
            None => {
                let mut name = "holds".to_string();
                let mut n = 2;
                while used(&name) || self.assert_names.iter().any(|(_, taken)| *taken == name) {
                    name = format!("holds{}", n);
                    n += 1;
                }
                self.assert_names.push((span.lo, name.clone()));
                name
            }
        };
        let line_start = text[..span.lo as usize].rfind('\n').map_or(0, |i| i + 1);
        let indent: String = text[line_start..span.lo as usize].chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
        let replace = format!("const {} = {}\n{}assert {}", name, self.text(cond), indent, name);
        let d = Diagnostic::warning("W0005", "this `assert` condition changes the program, and a release build leaves it out", at, what)
            .related(span, "a release build does not run this `assert`, so this change is made only in a debug build")
            .fix(format!("work the condition out before the `assert`, in `{}`", name), vec![edit(span, replace)]);
        self.warn(d);
    }

    fn string_literal(&mut self, parts: &[ast::StrPart], span: Span, exp: Option<&Ty>) -> ir::Expr {
        let wants_string = matches!(exp.map(literal_target), Some(Ty::String));
        if parts.iter().all(|p| matches!(p, ast::StrPart::Lit(_))) {
            let mut s = String::new();
            for p in parts {
                if let ast::StrPart::Lit(l) = p {
                    s.push_str(l);
                }
            }
            return if wants_string { self.mk(K::StringLit(s), Ty::String, span) } else { self.mk(K::StrLit(s), Ty::Str, span) };
        }
        let mut out = vec![];
        for p in parts {
            match p {
                ast::StrPart::Lit(l) => out.push(ir::IPart::Lit(l.clone())),
                ast::StrPart::Expr(x, spec) => {
                    if spec.is_none() && is_literal(x) {
                        self.literal_interpolation(x);
                    }
                    let v = self.expr(x, None);
                    if v.ty == Ty::Void {
                        self.err(Diagnostic::new("E0101", "this expression has no value to show", x.span, "it returns `void`"));
                    }
                    if let Some(spec) = spec {
                        if spec.precision.is_some() && !v.ty.is_float() && !v.ty.is_poison() {
                            self.err(Diagnostic::new("E0126", "`.N` decimals need a floating-point value", x.span, "this is not `f32` or `f64`"));
                        }
                        if spec.hex && !v.ty.is_int() && !v.ty.is_poison() {
                            self.err(Diagnostic::new("E0126", "`x` (hexadecimal) needs an integer", x.span, "this is not an integer"));
                        }
                    }
                    out.push(ir::IPart::Expr(v, spec.clone()));
                }
            }
        }
        self.mk(K::Interp(out), Ty::String, span)
    }

    /// Whether function `f` is a constructor: a static function of a type that returns that
    /// type, with its type arguments (SPEC.md section 9.2).
    fn is_constructor(&self, f: usize) -> bool {
        let info = &self.fns[f];
        !info.params.first().is_some_and(|p| p.is_self) && info.owner.as_ref().is_some_and(|o| *o == info.ret)
    }

    /// The constructor of struct or enum type `t` named `name`, if it has one.
    fn constructor_of(&self, t: &Ty, name: &str) -> Option<usize> {
        let f = match t {
            Ty::Struct(sid) => self.structs[*sid].methods.get(name).copied(),
            Ty::Enum(eid) => self.enums[*eid].methods.get(name).copied(),
            _ => None,
        }?;
        self.is_constructor(f).then_some(f)
    }

    /// The types an implicit member `name` is found in where a value of type `exp` is
    /// expected (SPEC.md section 9.2): of the types whose values `exp` takes (`T` for `T` and
    /// `T?`, `T` and `E` for `Result<T, E>`), those that have a variant or constructor named
    /// `name`, which must be PascalCase. Where an optional is expected, `Some` and `None` keep
    /// their meaning, and so do `Ok` and `Err` where a `Result` is.
    fn implicit_targets(&self, name: &str, exp: Option<&Ty>) -> Vec<Ty> {
        let Some(exp) = exp else { return vec![] };
        if !is_pascal(name) {
            return vec![];
        }
        let optional = matches!(exp, Ty::Option(_)) || matches!(exp, Ty::Result(v, _) if matches!(**v, Ty::Option(_)));
        match name {
            "Some" | "None" if optional => return vec![],
            "Ok" | "Err" if matches!(exp, Ty::Result(..)) => return vec![],
            _ => {}
        }
        let mut places = vec![literal_target(exp)];
        if let Ty::Result(_, e) = exp {
            places.push(e);
        }
        let mut out: Vec<Ty> = vec![];
        for t in places {
            let found = match t {
                Ty::Enum(eid) => self.enums[*eid].variants.iter().any(|v| v.name == name) || self.constructor_of(t, name).is_some(),
                Ty::Struct(_) => self.constructor_of(t, name).is_some(),
                _ => false,
            };
            if found && !out.contains(t) {
                out.push(t.clone());
            }
        }
        out
    }

    /// The one type an implicit member is found in, or `Err` after reporting that it names a
    /// member of several (E0148).
    fn implicit_target(&mut self, id: &ast::Ident, exp: Option<&Ty>) -> Result<Option<Ty>, ()> {
        let mut found = self.implicit_targets(&id.name, exp);
        if found.len() < 2 {
            return Ok(found.pop());
        }
        let shown: Vec<String> = found.iter().map(|t| self.show(t)).collect();
        let quoted: Vec<String> = shown.iter().map(|t| format!("`{}`", t)).collect();
        let mut d = Diagnostic::new(
            "E0148",
            format!("`{}` could be a member of {}", id.name, join_and(&quoted)),
            id.span,
            format!("a value of each of them is expected here, and each has a `{}`", id.name),
        );
        for (t, sh) in found.iter().zip(&shown) {
            if let Some(at) = self.ty_decl_span(t) {
                d = d.related(at, format!("`{}` is declared here", sh));
            }
        }
        for sh in &shown {
            let written = format!("{}.{}", sh.split('<').next().unwrap_or(sh), id.name);
            d = d.suggestion(format!("write `{}`", written), vec![edit(id.span, written.clone())]);
        }
        self.err(d);
        Err(())
    }

    /// A bare PascalCase name, or a call of one, that is not a local or one of the prelude's
    /// variants: an implicit member when the type it is expected to have is known.
    fn bare_member(&self, e: &ast::Expr) -> bool {
        let n = match &e.kind {
            ast::ExprKind::Name(n) => n,
            ast::ExprKind::Call { callee, .. } => match &callee.kind {
                ast::ExprKind::Name(n) => n,
                _ => return false,
            },
            _ => return false,
        };
        is_pascal(&n.name)
            && !matches!(n.name.as_str(), "Some" | "None" | "Ok" | "Err")
            && self.lookup_local(&n.name).is_none()
            && !matches!(self.globals.get(&n.name), Some(Sym::Fn(_) | Sym::Const(_)))
    }

    /// A chain of method calls that starts with a call of a bare member, as in
    /// `Text("a").tooltip("b")`: the member is looked up in the type the chain is expected
    /// to give.
    fn member_chain(&self, e: &ast::Expr) -> bool {
        match &e.kind {
            ast::ExprKind::Call { callee, .. } => match &callee.kind {
                ast::ExprKind::Name(_) => self.bare_member(e),
                ast::ExprKind::Field(inner, _) | ast::ExprKind::GenericField(inner, _, _) => matches!(inner.kind, ast::ExprKind::Call { .. }) && self.member_chain(inner),
                _ => false,
            },
            _ => false,
        }
    }

    /// A bare variant of the expected type `t`, as in `align: Center`.
    fn implicit_value(&mut self, t: Ty, id: &ast::Ident, span: Span) -> ir::Expr {
        if let Ty::Enum(eid) = t {
            if let Some(vi) = self.enums[eid].variants.iter().position(|v| v.name == id.name) {
                self.add_ref(Sym::Variant(eid, vi), id.span);
                let n = self.enums[eid].variants[vi].fields.len();
                if n > 0 {
                    self.err(Diagnostic::new("E0102", format!("`{}` holds {} value{}, so it must be called", id.name, n, if n == 1 { "" } else { "s" }), span, "add the values in parentheses"));
                    return ir::Expr::poison(span);
                }
                return self.mk(K::Variant(eid, vi, vec![], vec![]), Ty::Enum(eid), span);
            }
        }
        let shown = self.show(&t);
        if let Some(f) = self.constructor_of(&t, &id.name) {
            self.add_ref(Sym::Fn(f), id.span);
        }
        self.err(Diagnostic::new("E0102", format!("`{}` is a constructor of `{}`, so it must be called", id.name, shown), span, "add the arguments in parentheses"));
        ir::Expr::poison(span)
    }

    /// The error for a PascalCase name that is not declared where a struct or enum is
    /// expected, naming what that type has. `false` when `exp` is no such type.
    fn no_member(&mut self, id: &ast::Ident, exp: Option<&Ty>) -> bool {
        if !is_pascal(&id.name) || self.globals.contains_key(&id.name) || matches!(id.name.as_str(), "Some" | "None" | "Ok" | "Err") {
            return false;
        }
        let Some(t) = exp.map(literal_target) else { return false };
        let mut cands: Vec<(String, Option<Span>)> = vec![];
        let (what, methods) = match t {
            Ty::Enum(eid) => {
                cands.extend(self.enums[*eid].variants.iter().map(|v| (v.name.clone(), Some(v.span))));
                ("variant or constructor", self.enums[*eid].methods.clone())
            }
            Ty::Struct(sid) => ("constructor", self.structs[*sid].methods.clone()),
            _ => return false,
        };
        for (name, f) in methods {
            if self.is_constructor(f) && is_pascal(&name) {
                cands.push((name, Some(self.fns[f].span)));
            }
        }
        cands.sort_by(|a, b| a.0.cmp(&b.0));
        let shown = self.show(t);
        let mut d = Diagnostic::new("E0103", format!("`{}` has no {} `{}`", shown, what, id.name), id.span, format!("{} `{}` is expected here", article(&shown), shown));
        if let Some((best, at)) = closest(&id.name, &cands) {
            if let Some(at) = at {
                d = d.related(at, "a similar name is declared here");
            }
            let line = self.line_of(id.span);
            d = d.suggestion(format!("change `{}` to `{}` on line {}", id.name, best, line), vec![edit(id.span, best.clone())]);
        }
        self.err(d);
        true
    }

    fn name(&mut self, id: &ast::Ident, exp: Option<&Ty>) -> ir::Expr {
        let span = id.span;
        if let Some(l) = self.resolve_local(&id.name) {
            self.cur.local_refs[l].push(span);
            let ty = self.cur.locals[l].ty.clone();
            return self.mk(K::Local(l), ty, span);
        }
        match self.implicit_target(id, exp) {
            Ok(Some(t)) => return self.implicit_value(t, id, span),
            Ok(None) => {}
            Err(()) => return ir::Expr::poison(span),
        }
        match id.name.as_str() {
            "None" => {
                return match exp {
                    Some(t @ Ty::Option(_)) => self.mk(K::NoneLit, t.clone(), span),
                    // `return None` from a function returning `Result<T?>`.
                    Some(Ty::Result(v, _)) if matches!(**v, Ty::Option(_)) => self.mk(K::NoneLit, (**v).clone(), span),
                    Some(Ty::Poison) => ir::Expr::poison(span),
                    _ => {
                        self.err(Diagnostic::new("E0107", "cannot tell which type of optional `None` is", span, "add a type annotation, as in `const x: i64? = None`"));
                        ir::Expr::poison(span)
                    }
                };
            }
            "print" | "eprint" | "error" | "panic" | "Some" | "Ok" | "Err" => {
                self.err(Diagnostic::new("E0101", format!("`{}` must be called", id.name), span, "add the arguments in parentheses"));
                return ir::Expr::poison(span);
            }
            "math" | "os" | "time" => {
                self.err(Diagnostic::new("E0101", format!("`{}` is a module, not a value", id.name), span, "use one of its items, as in `math.sqrt(x)`"));
                return ir::Expr::poison(span);
            }
            _ => {}
        }
        match self.globals.get(&id.name).copied() {
            Some(sym @ Sym::Const(_)) => self.sym_value(sym, id, span, exp),
            Some(Sym::Module(m)) => {
                let mname = self.module_names[m].clone();
                self.err(Diagnostic::new("E0101", format!("`{}` is a module, not a value", id.name), span, format!("use one of its items, as in `{}.name`; it is the file {}.uni", id.name, mname.replace('.', "/"))));
                ir::Expr::poison(span)
            }
            _ => self.name_value(id, span, exp),
        }
    }

    /// The value of a constant, or the error for a name that is not a value.
    fn sym_value(&mut self, sym: Sym, id: &ast::Ident, span: Span, exp: Option<&Ty>) -> ir::Expr {
        match sym {
            Sym::Const(c) => {
                self.add_ref(Sym::Const(c), span);
                if self.consts[c].state == 1 {
                    self.err(Diagnostic::new("E0120", format!("`{}` is defined in terms of itself", id.name), span, "used inside its own definition"));
                    return ir::Expr::poison(span);
                }
                if self.consts[c].state == 0 {
                    let saved = std::mem::replace(&mut self.cur, Ctx::global());
                    self.check_const(c);
                    self.cur = saved;
                }
                let mut v = self.consts[c].value.clone().unwrap_or_else(|| ir::Expr::poison(span));
                v.span = span;
                // A literal constant takes the type the context asks for, like the literal itself.
                if let (K::Int(n), Some(t)) = (&v.kind, exp.map(literal_target)) {
                    if let Ty::Int(k) = t {
                        if self.consts[c].decl.ty.is_none() && *n >= k.min() && *n <= k.max() {
                            v.ty = t.clone();
                        }
                    }
                }
                v
            }
            Sym::Fn(f) => {
                self.add_ref(Sym::Fn(f), span);
                self.fn_value(f, id, span, exp)
            }
            Sym::Struct(_) | Sym::Enum(_) => {
                self.err(Diagnostic::new("E0101", format!("`{}` is a type, not a value", id.name), span, "write a struct literal or call one of its functions"));
                ir::Expr::poison(span)
            }
            _ => {
                self.unknown_name(id);
                ir::Expr::poison(span)
            }
        }
    }

    /// A named function where a C function pointer (`extern fn` type) is expected, as in
    /// `c.qsort(items, n, 8, compare)`. C calls it with C's conventions, so it takes read-only
    /// parameters and has one signature.
    fn c_fn_value(&mut self, f: usize, id: &ast::Ident, span: Span) -> ir::Expr {
        let info = &self.fns[f];
        let why = if !info.tparams.is_empty() {
            Some("it is generic, and a C function pointer has one signature")
        } else if info.is_async {
            Some("it is `async`, and C cannot wait for a task")
        } else if info.ret_ref {
            Some("it returns a view (`&T`)")
        } else if info.params.iter().any(|p| p.mode != ParamMode::Read) {
            Some("it has a `mut` or `own` parameter, and C passes every argument by value")
        } else {
            None
        };
        if let Some(why) = why {
            self.err(Diagnostic::new("E0607", format!("`{}` cannot be a C function pointer", id.name), span, why));
            return ir::Expr::poison(span);
        }
        let params: Vec<Ty> = info.params.iter().map(|p| p.ty.clone()).collect();
        let ret = info.ret.clone();
        self.mk(K::CFnRef(f), Ty::CFn(params, Box::new(ret)), span)
    }

    /// A closure literal checked where a C function pointer is expected. A C function pointer
    /// carries no data, so the closure may not capture anything; the data goes through a
    /// `*void` argument instead (SPEC.md section 14).
    fn closure_to_c_fn(&mut self, c: ir::Expr) -> ir::Expr {
        let span = c.span;
        let (ps, r) = match &c.ty {
            Ty::Fn(ps, r, m) if m.all_read() => (ps.clone(), r.clone()),
            _ => return c,
        };
        let K::Closure(lit) = &c.kind else { return c };
        if !lit.captures.is_empty() {
            self.err(Diagnostic::new(
                "E0607",
                "a closure that captures variables cannot be a C function pointer",
                span,
                "it uses variables from around it; a C function pointer carries no data, so pass a `*void` to them as C's user data instead",
            ));
            return ir::Expr::poison(span);
        }
        if !lit.targs.is_empty() {
            self.err(Diagnostic::new("E0607", "a closure in a generic function cannot be a C function pointer", span, "C calls one function with one signature; declare a function at the top level"));
            return ir::Expr::poison(span);
        }
        let fid = lit.fid;
        self.mk(K::CFnRef(fid), Ty::CFn(ps, r), span)
    }

    /// A named function used as a value, as in `items.sort_by(shorter)`, or a method, as in
    /// `on_click: Counter.increment`: a function whose first parameter is its receiver.
    /// `subst` holds the type arguments its type gives a method (`Stack<i64>.clear`).
    fn fn_value(&mut self, f: usize, id: &ast::Ident, span: Span, exp: Option<&Ty>) -> ir::Expr {
        self.fn_value_with(f, id, span, exp, HashMap::new())
    }

    fn fn_value_with(&mut self, f: usize, id: &ast::Ident, span: Span, exp: Option<&Ty>, mut subst: HashMap<u32, Ty>) -> ir::Expr {
        if let Some(Ty::CFn(..)) = exp {
            return self.c_fn_value(f, id, span);
        }
        let info = &self.fns[f];
        let why = if info.is_async && info.params.iter().any(|p| p.mode != ParamMode::Read || (p.copied.is_none() && !is_plain_copy(&p.ty, self))) {
            Some("it is `async` and takes an argument it cannot copy for its task; wrap the call in a closure")
        } else if info.is_extern {
            Some("it is an `extern fn`; wrap the call in a closure inside `unsafe`")
        } else if info.blocking {
            Some("it is `@blocking`, which a `fn` value cannot say; wrap the call in a closure")
        } else if info.ret_ref {
            Some("it returns a view (`&T`)")
        } else if info.params.len() > Modes::MAX && info.params.iter().any(|p| p.mode != ParamMode::Read) {
            Some("it has more than 32 parameters, some of them `mut` or `own`; wrap the call in a closure")
        } else {
            None
        };
        if let Some(why) = why {
            self.err(Diagnostic::new("E0139", format!("`{}` cannot be used as a value", id.name), span, why));
            return ir::Expr::poison(span);
        }
        let params: Vec<Ty> = info.params.iter().map(|p| p.ty.clone()).collect();
        let own_modes = Modes::of(info.params.iter().map(|p| p.mode));
        // Calling an async function as a value starts its task.
        let ret = if info.is_async { Ty::Task(Box::new(info.ret.clone())) } else { info.ret.clone() };
        let tparams = info.tparams.clone();
        let expected = exp.map(|t| match t {
            Ty::Option(i) => &**i,
            o => o,
        });
        let expected = match expected {
            Some(Ty::Fn(eps, er, em)) => Some((eps.clone(), er.clone(), *em)),
            _ => None,
        };
        if tparams.iter().any(|p| !subst.contains_key(p)) {
            // The type arguments come from the `fn` type the value is used as.
            if let Some((eps, er, _)) = &expected {
                for (p, e) in params.iter().zip(eps) {
                    self.unify(p, e, &mut subst, &tparams);
                }
                self.unify(&ret, er, &mut subst, &tparams);
            }
            if tparams.iter().any(|p| !subst.contains_key(p)) {
                self.err(Diagnostic::new("E0107", format!("cannot tell the type arguments of `{}` here", id.name), span, format!("use it where a `fn` type is expected, or write them out in a closure: `(x) => {}(x)`", id.name)));
                return ir::Expr::poison(span);
            }
        }
        let params: Vec<Ty> = params.iter().map(|t| self.subst(t, &subst)).collect();
        let ret = self.subst(&ret, &subst);
        let targs: Vec<Ty> = tparams.iter().map(|p| subst[p].clone()).collect();
        // Where a `fn` type is expected, the value takes its modes, when each parameter has
        // the same mode or is read-only: a function that changes and keeps nothing may be
        // given a value to change or to keep. The wrapper the value calls bridges the two.
        let modes = match &expected {
            Some((eps, _, em)) if eps.len() == params.len() && own_modes != *em => {
                if !own_modes.fits(*em) {
                    let k = (0..params.len()).find(|&k| own_modes.get(k) != em.get(k) && own_modes.get(k) != ParamMode::Read).unwrap_or(0);
                    let p = &self.fns[f].params[k];
                    let (pname, pmode, pspan) = (p.name.clone(), p.mode, p.span);
                    let want = em.get(k);
                    let shown = self.show(&fn_ty(eps.clone(), ret.clone(), *em));
                    let has = if pmode == ParamMode::Mut { format!("changes its argument `{}`", pname) } else { format!("keeps its argument `{}`", pname) };
                    let given = match want {
                        ParamMode::Read => "lends it read-only",
                        ParamMode::Mut => "lends it to be changed, not kept",
                        ParamMode::Own => "gives it to keep, not to change in the caller's place",
                    };
                    let d = Diagnostic::new("E0215", format!("`{}` {}, but the `{}` expected here {}", id.name, has, shown, given), span, format!("a `{}` is expected here", shown))
                        .related(pspan, format!("declared `{}{}` here", mode_prefix(pmode), pname));
                    self.err(d);
                    return ir::Expr::poison(span);
                }
                *em
            }
            _ => own_modes,
        };
        self.mk(K::FnRef(f, targs), fn_ty(params, ret, modes), span)
    }

    fn name_value(&mut self, id: &ast::Ident, span: Span, exp: Option<&Ty>) -> ir::Expr {
        match self.globals.get(&id.name).copied() {
            Some(sym) => self.sym_value(sym, id, span, exp),
            None => {
                if !self.no_member(id, exp) {
                    self.unknown_name(id);
                }
                ir::Expr::poison(span)
            }
        }
    }

    /// The module a name stands for, if it is an imported file and not a local.
    fn imported_module(&self, base: &ast::Expr) -> Option<usize> {
        match &base.kind {
            ast::ExprKind::Name(n) if self.lookup_local(&n.name).is_none() => self.imports.get(&n.name).copied(),
            // `ui.testing.start(...)`: a module inside another, which this file imports too
            // (`import ui.testing`).
            ast::ExprKind::Field(inner, sub) => {
                let outer = self.imported_module(inner)?;
                let dotted = format!("{}.{}", self.module_names[outer], sub.name);
                self.imports.values().copied().find(|&m| self.module_names[m] == dotted)
            }
            _ => None,
        }
    }

    /// `shapes.area(c)` and `shapes.largest<i64>(xs)`
    fn module_fn_call(&mut self, m: usize, name: &ast::Ident, args: &[ast::Arg], span: Span, _subst: HashMap<u32, Ty>, targs: Option<(&[ast::TypeExpr], Span)>) -> ir::Expr {
        let Some(sym) = self.module_item(m, name) else {
            for a in args {
                self.expr(&a.value, None);
            }
            return ir::Expr::poison(span);
        };
        let Sym::Fn(f) = sym else {
            self.err(Diagnostic::new("E0101", format!("`{}` is not a function", name.name), name.span, "it cannot be called"));
            return ir::Expr::poison(span);
        };
        self.add_ref(Sym::Fn(f), name.span);
        if let Some(wants) = self.module_prefixes.get(m).filter(|p| p.starts_with(crate::modules::STD_PREFIX)).and_then(|_| crate::assets::wants(&self.module_names[m], &name.name)) {
            self.check_asset(&format!("{}.{}", self.module_names[m], name.name), wants, args, span);
        }
        let mut subst = HashMap::new();
        if let Some((targs, tspan)) = targs {
            let params = self.fns[f].tparams.clone();
            if params.len() != targs.len() {
                self.err(Diagnostic::new(
                    "E0115",
                    format!("`{}` takes {} type argument{}, found {}", name.name, params.len(), if params.len() == 1 { "" } else { "s" }, targs.len()),
                    tspan,
                    "wrong number of type arguments",
                ));
                return ir::Expr::poison(span);
            }
            for (p, t) in params.iter().zip(targs) {
                let ty = self.resolve_type(t);
                subst.insert(*p, ty);
            }
        }
        self.call_expr(f, args, span, None, subst)
    }

    /// The path given to an asset function (`ui.asset`, `assets.read`, `assets.text`): written
    /// out as a string, and the path of a file in the `assets` folder of the package where the
    /// call is (E0510). The standard library's own calls pass paths along unchecked.
    fn check_asset(&mut self, func: &str, wants: crate::assets::Wants, args: &[ast::Arg], span: Span) {
        let here = self.module_at(span);
        let Some(root) = self.module_roots.get(here).cloned() else { return };
        if root.as_os_str() == "<std>" {
            return;
        }
        let Some(arg) = args.iter().find(|a| a.name.as_ref().map_or(true, |n| n.name == "path")) else { return };
        let written = match &arg.value.kind {
            ast::ExprKind::Str(parts) if parts.iter().all(|p| matches!(p, ast::StrPart::Lit(_))) => Some(parts.iter().map(|p| if let ast::StrPart::Lit(t) = p { t.as_str() } else { "" }).collect::<String>()),
            _ => None,
        };
        let Some(path) = written else {
            self.err(Diagnostic::new(
                "E0510",
                format!("the path given to `{}` is not written out", func),
                arg.value.span,
                "an asset's path is a string written in the code, as in \"images/logo.png\", so that it is checked when compiling; `assets.read_named` takes one made while the program runs",
            ));
            return;
        };
        if let Err(p) = crate::assets::check(&root, &path, wants) {
            let mut d = Diagnostic::new("E0510", p.message, arg.value.span, p.label);
            if let Some(m) = p.meant {
                d = d.suggestion(format!("write \"{}\"", m), vec![crate::diag::edit(arg.value.span, format!("\"{}\"", m))]);
            }
            self.err(d);
        }
    }

    /// `module.Interface` in a bound, an `implements` list or `any`.
    fn qualified_iface(&mut self, m: &ast::Ident, n: &ast::Ident) -> Option<usize> {
        let Some(idx) = self.imports.get(&m.name).copied() else {
            self.err(Diagnostic::new("E0501", format!("`{}` is not an imported module", m.name), m.span, format!("add `import {}` at the top of the file", m.name)));
            return None;
        };
        match self.module_item(idx, n)? {
            Sym::Iface(i) => {
                self.add_ref(Sym::Iface(i), n.span);
                Some(i)
            }
            _ => {
                self.err(Diagnostic::new("E0111", format!("`{}.{}` is not an interface", m.name, n.name), n.span, "expected an interface"));
                None
            }
        }
    }

    /// `module.Type` in a type, or `c.name` for an imported C header.
    fn qualified_type(&mut self, m: &ast::Ident, n: &ast::Ident, args: &[ast::TypeExpr], span: Span) -> Ty {
        if self.c_aliases.contains_key(&m.name) && args.is_empty() {
            return self.c_type_name(m, n, span, false);
        }
        let Some(idx) = self.imports.get(&m.name).copied() else {
            self.err(Diagnostic::new("E0501", format!("`{}` is not an imported module", m.name), m.span, format!("add `import {}` at the top of the file, or import a C header", m.name)));
            return Ty::Poison;
        };
        let Some(sym) = self.module_item(idx, n) else { return Ty::Poison };
        match sym {
            Sym::Alias(i) => {
                self.add_ref(Sym::Alias(i), n.span);
                self.alias_type(i, args, span)
            }
            Sym::Struct(id) => {
                self.add_ref(Sym::Struct(id), n.span);
                let want = self.structs[id].tparams.len();
                if want != args.len() {
                    self.err(Diagnostic::new(
                        "E0115",
                        format!("`{}` takes {} type argument{}, found {}", n.name, want, if want == 1 { "" } else { "s" }, args.len()),
                        span,
                        "wrong number of type arguments",
                    ));
                    return Ty::Poison;
                }
                if want == 0 {
                    return Ty::Struct(id);
                }
                let targs: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
                if targs.iter().any(|t| t.is_poison()) {
                    return Ty::Poison;
                }
                Ty::Struct(self.instance(id, targs, span))
            }
            Sym::Enum(id) => {
                self.add_ref(Sym::Enum(id), n.span);
                Ty::Enum(id)
            }
            Sym::Iface(_) => {
                self.err(Diagnostic::new("E0133", format!("`{}.{}` is an interface, not a type", m.name, n.name), span, format!("use `Box<any {}.{}>`, or a type parameter", m.name, n.name)));
                Ty::Poison
            }
            _ => {
                self.err(Diagnostic::new("E0101", format!("`{}.{}` is not a type", m.name, n.name), span, "a function or constant"));
                Ty::Poison
            }
        }
    }

    fn unknown_name(&mut self, id: &ast::Ident) {
        // An import for other systems only (`@target`), or a declaration for them.
        if crate::targets::dropped(&id.name).is_some() {
            let systems = crate::targets::dropped(&id.name).map(|d| d.1).unwrap_or_default();
            let d = Diagnostic::new("E0110", format!("`{}` is declared only for {}", id.name, systems), id.span, "used here");
            self.err(crate::targets::explain(d, &id.name));
            return;
        }
        // A standard module written in Uni, such as `process` or `json`.
        if crate::modules::std_source(&id.name).is_some() {
            let at = Span::empty_at(self.src.files[self.src.file_index(id.span.lo)].base as u32);
            self.err(
                Diagnostic::new("E0504", format!("module `{}` is not imported", id.name), id.span, "used here")
                    .fix(format!("add `import {}` at the top of the file", id.name), vec![edit(at, format!("import {}\n", id.name))]),
            );
            return;
        }
        // A value by the name it has in another language (`nil` was answered with `uuid.nil`).
        let ours = match id.name.as_str() {
            "nil" | "undefined" | "nullptr" | "NULL" | "Nil" | "none" | "Null" => Some(("None", "no value is `None`, of an optional type `T?`")),
            "True" | "TRUE" => Some(("true", "written `true`")),
            "False" | "FALSE" => Some(("false", "written `false`")),
            _ => None,
        };
        if let Some((ours, label)) = ours {
            if self.resolve_local(ours).is_none() && !self.globals.contains_key(ours) {
                let line = self.line_of(id.span);
                let d = Diagnostic::new("E0110", format!("unknown name `{}`", id.name), id.span, label).suggestion(format!("change `{}` to `{}` on line {}", id.name, ours, line), vec![edit(id.span, ours.to_string())]);
                self.err(d);
                return;
            }
        }
        let mut candidates: Vec<(String, Option<Span>)> = vec![];
        for scope in &self.cur.scopes {
            for &l in scope {
                candidates.push((self.cur.locals[l].name.clone(), Some(self.cur.locals[l].decl)));
            }
        }
        for (name, sym) in &self.globals {
            if matches!(sym, Sym::Fn(_) | Sym::Const(_)) {
                candidates.push((name.clone(), Some(self.sym_span(*sym))));
            }
        }
        // `Center` where no type is expected: the types that have such a member.
        let mut owners: Vec<String> = vec![];
        if is_pascal(&id.name) {
            for (tname, sym) in &self.globals {
                let t = match sym {
                    Sym::Enum(e) => Ty::Enum(*e),
                    Sym::Struct(s) => Ty::Struct(*s),
                    _ => continue,
                };
                let variant = matches!(t, Ty::Enum(e) if self.enums[e].variants.iter().any(|v| v.name == id.name));
                if variant || self.constructor_of(&t, &id.name).is_some() {
                    owners.push(tname.clone());
                }
            }
            owners.sort();
        }
        if let Some(label) = Self::type_called(&id.name) {
            self.err(Diagnostic::new("E0110", format!("`{}` is a type, not a value", id.name), id.span, label));
            return;
        }
        let label = if owners.is_empty() { "not declared in this scope" } else { "a variant or constructor is written with its type where no type is expected" };
        let mut d = Diagnostic::new("E0110", format!("unknown name `{}`", id.name), id.span, label);
        for o in owners.iter().take(3) {
            let written = format!("{}.{}", o, id.name);
            d = d.suggestion(format!("write `{}`", written), vec![edit(id.span, written.clone())]);
        }
        if !owners.is_empty() {
            // The suggestions above are the fixes.
        } else if let Some((best, at)) = closest(&id.name, &candidates) {
            if let Some(at) = at {
                d = d.related(at, "a similar name is declared here");
            }
            let line = self.line_of(id.span);
            d = d.suggestion(format!("change `{}` to `{}` on line {}", id.name, best, line), vec![edit(id.span, best.clone())]);
        } else if id.name == "math" || id.name == "os" {
            // handled elsewhere
        }
        d = self.std_import_fixes(d, &id.name, id.span);
        self.err(d);
    }

    /// For a name that is not declared but that standard library modules export: a fix for
    /// each (at most three) that writes `module.name`, importing the module if this file does
    /// not yet.
    fn std_import_fixes(&self, mut d: Diagnostic, name: &str, at: Span) -> Diagnostic {
        let start = Span::empty_at(self.src.files[self.src.file_index(at.lo)].base as u32);
        for m in std_exporters(name).into_iter().take(3) {
            let imported = self.modules.contains_key(m) || self.imports.contains_key(m);
            let mut edits = vec![];
            if !imported {
                edits.push(edit(start, format!("import {}\n", m)));
            }
            edits.push(edit(at, format!("{}.{}", m, name)));
            let what = if imported { format!("write `{}.{}`", m, name) } else { format!("import `{}` and write `{}.{}`", m, m, name) };
            d = d.suggestion(what, edits);
        }
        d
    }

    fn auto_deref(&mut self, mut b: ir::Expr) -> ir::Expr {
        if let Ty::Shared(inner, _) = &b.ty {
            let t = (**inner).clone();
            let span = b.span;
            b = self.mk(K::Coerce(Coerce::SharedDeref, Box::new(b)), t, span);
        }
        while let Ty::Boxed(inner) = &b.ty {
            if matches!(**inner, Ty::Any(_)) {
                break;
            }
            let t = (**inner).clone();
            let span = b.span;
            b = self.mk(K::Coerce(Coerce::BoxDeref, Box::new(b)), t, span);
        }
        b
    }

    fn type_of_name(&mut self, base: &ast::Expr) -> Option<Ty> {
        match &base.kind {
            // `shapes.Circle` and `shapes.Stack<i64>`
            // `shapes.LIMIT.min(x)` and `shapes.area.x` name a constant or a function: not a type.
            ast::ExprKind::Field(b, n) | ast::ExprKind::GenericField(b, n, _)
                if self.imported_module(b).is_some()
                    && n.name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false)
                    && !matches!(self.imported_module(b).and_then(|m| self.own_items[m].get(&n.name)).map(|v| v.0), Some(Sym::Const(_)) | Some(Sym::Fn(_))) =>
            {
                let args: &[ast::TypeExpr] = match &base.kind {
                    ast::ExprKind::GenericField(_, _, a) => a,
                    _ => &[],
                };
                let ab = match &b.kind {
                    ast::ExprKind::Name(a) => a.clone(),
                    _ => unreachable!(),
                };
                let ab = ab.clone();
                match self.qualified_type(&ab, n, args, base.span) {
                    Ty::Poison => Some(Ty::Poison),
                    t => Some(t),
                }
            }
            ast::ExprKind::Name(n) => {
                if self.lookup_local(&n.name).is_some() {
                    return None;
                }
                if let Some(k) = IntKind::from_name(&n.name) {
                    return Some(Ty::Int(k));
                }
                match n.name.as_str() {
                    "f32" => Some(Ty::F32),
                    "f64" => Some(Ty::F64),
                    "String" => Some(Ty::String),
                    "List" => Some(Ty::List(Box::new(Ty::Poison))),
                    "Map" => Some(Ty::Map(Box::new(Ty::Poison), Box::new(Ty::Poison))),
                    "Set" => Some(Ty::Set(Box::new(Ty::Poison))),
                    "Arena" => Some(Ty::Arena),
                    "Box" => Some(Ty::Boxed(Box::new(Ty::Poison))),
                    "Mutex" if !self.globals.contains_key("Mutex") => Some(Ty::Mutex(Box::new(Ty::Poison))),
                    "Channel" if !self.globals.contains_key("Channel") => Some(Ty::Channel(Box::new(Ty::Poison))),
                    "RwLock" if !self.globals.contains_key("RwLock") => Some(Ty::RwLock(Box::new(Ty::Poison))),
                    "Atomic" if !self.globals.contains_key("Atomic") => Some(Ty::Atomic(Box::new(Ty::Poison))),
                    _ => match self.globals.get(&n.name).copied() {
                        Some(Sym::Struct(id)) => Some(Ty::Struct(id)),
                        Some(Sym::Enum(id)) => Some(Ty::Enum(id)),
                        Some(Sym::Alias(i)) => Some(self.alias_type(i, &[], n.span)),
                        _ => None,
                    },
                }
            }
            // `Tree<str>.Leaf`
            ast::ExprKind::TypePath { name, args } if matches!(self.globals.get(&name.name), Some(Sym::Enum(_))) && self.lookup_local(&name.name).is_none() => {
                Some(self.resolve_type(&ast::TypeExpr::Named { name: name.clone(), args: args.clone(), span: base.span }))
            }
            _ => None,
        }
    }

    /// Whether `name` is a module built into the compiler here, and not a variable, nor a module
    /// this file imports whose last name is the same: `testing` after `import ui.testing`.
    fn is_built_in_module(&self, name: &str) -> bool {
        STD_MODULES.contains(&name) && self.lookup_local(name).is_none() && (self.modules.contains_key(name) || !self.imports.contains_key(name))
    }

    fn module_of(&mut self, base: &ast::Expr) -> Option<String> {
        if let ast::ExprKind::Name(n) = &base.kind {
            let internal = n.name == "sys" && !self.c_prefix().starts_with(crate::modules::STD_PREFIX);
            if !internal && self.is_built_in_module(&n.name) {
                if !self.modules.contains_key(&n.name) {
                    self.err(
                        Diagnostic::new("E0504", format!("module `{}` is not imported", n.name), n.span, "used here")
                            .fix(format!("add `import {}` at the top of the file", n.name), vec![edit(Span::empty_at(self.src.files[self.src.file_index(n.span.lo)].base as u32), format!("import {}\n", n.name))]),
                    );
                }
                return Some(n.name.clone());
            }
        }
        None
    }

    fn field(&mut self, base: &ast::Expr, name: &ast::Ident, span: Span, _exp: Option<&Ty>) -> ir::Expr {
        if self.index.is_some() {
            self.index_static_dot(base, name);
            if name.name.is_empty() && (self.imported_module(base).is_some() || self.module_of_quiet(base) || self.type_of_name(base).is_some() || self.c_namespace(base).is_some()) {
                return ir::Expr::poison(span);
            }
        }
        if let Some(m) = self.imported_module(base) {
            if !name.name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) || self.own_items[m].get(&name.name).map(|i| matches!(i.0, Sym::Const(_))).unwrap_or(false) {
                let Some(sym) = self.module_item(m, name) else { return ir::Expr::poison(span) };
                return self.sym_value(sym, name, span, _exp);
            }
        }
        if self.c_namespace(base).is_some() {
            return match self.c_item(name) {
                Some(crate::cimport::CItem::Value(t)) => self.mk(K::CValue(name.name.clone()), t, span),
                // A C function as a value is a C function pointer.
                Some(crate::cimport::CItem::Func { params, ret, variadic: false }) => self.mk(K::CValue(name.name.clone()), Ty::CFn(params, Box::new(ret)), span),
                Some(crate::cimport::CItem::Func { .. }) => {
                    self.err(Diagnostic::new("E0101", format!("`{}` is a variadic C function, which is not a value", name.name), name.span, "call it, as in `c.name(...)`"));
                    ir::Expr::poison(span)
                }
                Some(crate::cimport::CItem::Type(_)) => {
                    self.err(Diagnostic::new("E0101", format!("`{}` is a C type, not a value", name.name), name.span, "use it in a type, as in `*c.name`"));
                    ir::Expr::poison(span)
                }
                None => ir::Expr::poison(span),
            };
        }
        if let Some(m) = self.module_of(base) {
            // `os.TARGET`: the system the program is built for, as `@target` names it.
            if m == "os" && name.name == "TARGET" {
                return self.mk(K::StrLit(crate::targets::current().to_string()), Ty::Str, span);
            }
            if m == "math" {
                let c: Option<&'static str> = match name.name.as_str() {
                    "PI" => Some("PI"),
                    "E" => Some("E"),
                    "TAU" => Some("TAU"),
                    "INF" => Some("INF"),
                    _ => None,
                };
                if let Some(c) = c {
                    return self.mk(K::MathConst(c), Ty::F64, span);
                }
            }
            self.err(Diagnostic::new("E0505", format!("module `{}` has no item `{}`", m, name.name), name.span, "not provided"));
            return ir::Expr::poison(span);
        }
        // `Stack<i64>.clear`: a method of a generic struct, its type arguments written.
        let written_struct = match &base.kind {
            ast::ExprKind::TypePath { name: tn, args } if matches!(self.globals.get(&tn.name), Some(Sym::Struct(_))) && self.lookup_local(&tn.name).is_none() => {
                Some(self.resolve_type(&ast::TypeExpr::Named { name: tn.clone(), args: args.clone(), span: base.span }))
            }
            _ => None,
        };
        if let Some(t) = written_struct.or_else(|| self.type_of_name(base)) {
            // `Counter.increment`: a method, or a function of the type, as a value.
            let method = match &t {
                Ty::Struct(sid) => self.structs[*sid].methods.get(&name.name).copied(),
                Ty::Enum(eid) => self.enums[*eid].methods.get(&name.name).copied(),
                _ => None,
            };
            if let Some(f) = method {
                self.add_ref(Sym::Fn(f), name.span);
                self.check_fn_visible(f, name.span, "used here");
                // A generic type written without its type arguments takes them from the `fn`
                // type expected, as a generic function does.
                let written = !matches!(base.kind, ast::ExprKind::Name(_));
                let subst = match &t {
                    Ty::Struct(sid) if written || self.structs[*sid].tparams.is_empty() => self.struct_subst(*sid),
                    Ty::Enum(eid) if written || self.enums[*eid].tparams.is_empty() => self.enum_subst(*eid),
                    _ => HashMap::new(),
                };
                let tn = self.show(&t);
                let id = ast::Ident { name: format!("{}.{}", tn, name.name), span: name.span };
                return self.fn_value_with(f, &id, span, _exp, subst);
            }
            let t = match t {
                Ty::Enum(tid) if !self.enums[tid].tparams.is_empty() => match self.enum_target(tid, _exp) {
                    Some(i) => Ty::Enum(i),
                    None => {
                        let n = self.enums[tid].decl.name.name.clone();
                        self.err(Diagnostic::new("E0107", format!("cannot tell the type arguments of `{}` here", n), span, format!("write them out, as in `{}<i64>.{}`, or add a type annotation", n, name.name)));
                        return ir::Expr::poison(span);
                    }
                },
                other => other,
            };
            if let Ty::Enum(eid) = &t {
                if let ast::ExprKind::Name(tn) = &base.kind {
                    self.add_ref(Sym::Enum(*eid), tn.span);
                }
                if let Some(vi) = self.enums[*eid].variants.iter().position(|v| v.name == name.name) {
                    self.add_ref(Sym::Variant(*eid, vi), name.span);
                    if !self.enums[*eid].variants[vi].fields.is_empty() {
                        let n = self.enums[*eid].variants[vi].fields.len();
                        self.err(Diagnostic::new(
                            "E0102",
                            format!("`{}` holds {} value{}, so it must be called", name.name, n, if n == 1 { "" } else { "s" }),
                            span,
                            "add the values in parentheses",
                        ));
                        return ir::Expr::poison(span);
                    }
                    return self.mk(K::Variant(*eid, vi, vec![], vec![]), Ty::Enum(*eid), span);
                }
                return self.unknown_variant(*eid, name);
            }
            let tn = self.show(&t);
            self.err(Diagnostic::new("E0103", format!("`{}` has no constant `{}`", tn, name.name), name.span, "call a function with `()`, or use a value of this type"));
            return ir::Expr::poison(span);
        }
        if let Some(e) = self.captured_path(base, name, span) {
            return e;
        }
        let b = self.expr(base, None);
        let b = self.auto_deref(b);
        self.index_dot(name, &b.ty.clone());
        if name.name.is_empty() {
            // `value.` with nothing after it yet: the parser has reported it.
            return ir::Expr::poison(span);
        }
        match &b.ty.clone() {
            Ty::Struct(sid) => {
                if let Some(fi) = self.structs[*sid].fields.iter().position(|f| f.name == name.name) {
                    self.add_ref(Sym::Field(*sid, fi), name.span);
                    self.check_field_visible(*sid, fi, name.span);
                    let t = self.structs[*sid].fields[fi].ty.clone();
                    return self.mk(K::Field(Box::new(b), fi), t, span);
                }
                if self.structs[*sid].methods.contains_key(&name.name) {
                    self.err(Diagnostic::new("E0103", format!("`{}` is a method, so it must be called", name.name), name.span, "add `()`"));
                    return ir::Expr::poison(span);
                }
                let candidates: Vec<(String, Option<Span>)> = self.structs[*sid].fields.iter().map(|f| (f.name.clone(), Some(f.span))).collect();
                let sname = self.structs[*sid].name.clone();
                let mut d = Diagnostic::new("E0103", format!("`{}` has no field `{}`", sname, name.name), name.span, "unknown field");
                if let Some((best, at)) = closest(&name.name, &candidates) {
                    if let Some(at) = at {
                        d = d.related(at, "a similar field is declared here");
                    }
                    let line = self.line_of(name.span);
                    d = d.suggestion(format!("change `{}` to `{}` on line {}", name.name, best, line), vec![edit(name.span, best.clone())]);
                }
                self.err(d);
                ir::Expr::poison(span)
            }
            Ty::Error if name.name == "message" => self.mk(K::ErrorMessage(Box::new(b)), Ty::String, span),
            Ty::Str | Ty::String | Ty::List(_) | Ty::Slice(_) | Ty::Array(_, _) | Ty::Map(..) | Ty::Set(_) | Ty::CString if name.name == "len" => self.mk(K::Len(Box::new(b)), I64, span),
            Ty::CString if name.name == "ptr" => self.mk(K::Builtin(Builtin::CStringPtr, vec![ir::Arg { expr: b, mode: ParamMode::Read }]), Ty::Ptr(Box::new(Ty::Int(IntKind::U8))), span),
            Ty::Ptr(inner) if matches!(**inner, Ty::Struct(_)) => {
                // `p.field` reads through the pointer.
                self.need_unsafe("reading through a pointer", span);
                let t = (**inner).clone();
                let bs = b.span;
                let d = self.mk(K::Deref(Box::new(b)), t, bs);
                let Ty::Struct(sid) = d.ty else { unreachable!() };
                match self.structs[sid].fields.iter().position(|f| f.name == name.name) {
                    Some(i) => {
                        self.check_field_visible(sid, i, name.span);
                        let ft = self.structs[sid].fields[i].ty.clone();
                        self.mk(K::Field(Box::new(d), i), ft, span)
                    }
                    None => {
                        let sname = self.structs[sid].name.clone();
                        self.err(Diagnostic::new("E0103", format!("`{}` has no field `{}`", sname, name.name), name.span, "unknown field"));
                        ir::Expr::poison(span)
                    }
                }
            }
            Ty::CNamed(spelling) => self.c_field(b, spelling, name, span),
            Ty::Ptr(inner) if matches!(**inner, Ty::CNamed(_)) => {
                // `p.field` reads through the pointer.
                self.need_unsafe("reading through a pointer", span);
                let t = (**inner).clone();
                let bs = b.span;
                let d = self.mk(K::Deref(Box::new(b)), t.clone(), bs);
                let Ty::CNamed(spelling) = t else { unreachable!() };
                self.c_field(d, &spelling, name, span)
            }
            Ty::Poison => ir::Expr::poison(span),
            other => {
                let shown = self.show(other);
                let hint = if matches!(other, Ty::Str | Ty::String | Ty::List(_) | Ty::Slice(_) | Ty::Array(..)) {
                    "the only field is `len`".to_string()
                } else {
                    "unknown field".to_string()
                };
                let d = Diagnostic::new("E0103", format!("`{}` has no field `{}`", shown, name.name), name.span, hint);
                let d = self.say_meant(d, other, base.span, name, None, true);
                self.err(d);
                ir::Expr::poison(span)
            }
        }
    }

    fn unknown_variant(&mut self, eid: usize, name: &ast::Ident) -> ir::Expr {
        let candidates: Vec<(String, Option<Span>)> = self.enums[eid].variants.iter().map(|v| (v.name.clone(), Some(v.span))).collect();
        let ename = self.enums[eid].name.clone();
        let mut d = Diagnostic::new("E0103", format!("`{}` has no variant `{}`", ename, name.name), name.span, "unknown variant");
        if let Some((best, at)) = closest(&name.name, &candidates) {
            if let Some(at) = at {
                d = d.related(at, "a similar variant is declared here");
            }
            let line = self.line_of(name.span);
            d = d.suggestion(format!("change `{}` to `{}` on line {}", name.name, best, line), vec![edit(name.span, best.clone())]);
        }
        self.err(d);
        ir::Expr::poison(name.span)
    }

    fn index(&mut self, base: &ast::Expr, idx: &ast::Expr, span: Span) -> ir::Expr {
        let b = self.expr(base, None);
        let b = self.auto_deref(b);
        self.index_of(b, base.span, idx, span)
    }

    /// `b[idx]`, where `b` has been worked out already.
    fn index_of(&mut self, b: ir::Expr, base_span: Span, idx: &ast::Expr, span: Span) -> ir::Expr {
        let range = match &idx.kind {
            ast::ExprKind::Range { lo, hi, inclusive } => Some((lo, hi, *inclusive)),
            ast::ExprKind::Paren(inner) => match &inner.kind {
                ast::ExprKind::Range { lo, hi, inclusive } => Some((lo, hi, *inclusive)),
                _ => None,
            },
            _ => None,
        };
        if let Some((lo, hi, inclusive)) = range {
            let l = self.expr_as(lo, &I64);
            let h = self.expr_as(hi, &I64);
            let ty = match &b.ty {
                Ty::Str | Ty::String => Ty::Str,
                Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => Ty::Slice(e.clone()),
                Ty::Poison => return ir::Expr::poison(span),
                other => {
                    let shown = self.show(other);
                    self.err(Diagnostic::new("E0104", format!("`{}` cannot be sliced", shown), base_span, "expected text, a list, an array or a slice"));
                    return ir::Expr::poison(span);
                }
            };
            return self.mk(K::SliceRange(Box::new(b), Box::new(l), Box::new(h), inclusive), ty, span);
        }
        if let Ty::Map(k, v) = &b.ty {
            let (k, v) = ((**k).clone(), (**v).clone());
            let key = self.expr_as(idx, &Self::lookup_ty(&k));
            return self.mk(K::Index(Box::new(b), Box::new(key)), v, span);
        }
        if let Ty::Ptr(t) = &b.ty {
            let t = (**t).clone();
            self.need_unsafe("indexing a pointer", span);
            let i = self.expr_as(idx, &I64);
            return self.mk(K::Index(Box::new(b), Box::new(i)), t, span);
        }
        let i = self.expr_as(idx, &I64);
        let ty = match &b.ty {
            Ty::Str | Ty::String => Ty::Int(IntKind::U8),
            Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => (**e).clone(),
            Ty::Poison => return ir::Expr::poison(span),
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0104", format!("`{}` cannot be indexed", shown), base_span, "expected text, a list, an array or a slice"));
                return ir::Expr::poison(span);
            }
        };
        self.mk(K::Index(Box::new(b), Box::new(i)), ty, span)
    }

    fn unary(&mut self, op: UnOp, x: &ast::Expr, span: Span, exp: Option<&Ty>) -> ir::Expr {
        // The operand has the value's type: an `i64?` expected of `-x` is an `i64` made into one.
        let exp = exp.map(literal_target);
        match op {
            UnOp::Neg => {
                if let ast::ExprKind::Int(text) = &x.kind {
                    return self.int_literal(text, true, span, exp);
                }
                if let ast::ExprKind::Float(text) = &x.kind {
                    let mut v = self.expr(x, exp);
                    if let K::Float(_) = v.kind {
                        v.kind = K::Float(format!("-{}", text.replace('_', "")));
                        v.span = span;
                    }
                    return v;
                }
                let v = self.expr(x, exp);
                let v = self.unbox(v);
                let ok = match &v.ty {
                    Ty::Int(k) => k.signed(),
                    Ty::F32 | Ty::F64 | Ty::Poison => true,
                    _ => false,
                };
                if !ok {
                    let shown = self.show(&v.ty);
                    self.err(Diagnostic::new("E0104", format!("`-` cannot be used on `{}`", shown), span, "expected a signed integer or a float"));
                    return ir::Expr::poison(span);
                }
                let t = v.ty.clone();
                self.mk(K::Unary(op, Box::new(v)), t, span)
            }
            UnOp::Not => {
                let v = self.expr(x, Some(&Ty::Bool));
                let v = self.unbox(v);
                let v = self.coerce(v, &Ty::Bool);
                self.mk(K::Unary(op, Box::new(v)), Ty::Bool, span)
            }
            UnOp::BitNot => {
                let v = self.expr(x, exp);
                let v = self.unbox(v);
                if !v.ty.is_int() && !v.ty.is_poison() {
                    let shown = self.show(&v.ty);
                    self.err(Diagnostic::new("E0104", format!("`~` cannot be used on `{}`", shown), span, "expected an integer"));
                    return ir::Expr::poison(span);
                }
                let t = v.ty.clone();
                self.mk(K::Unary(op, Box::new(v)), t, span)
            }
        }
    }

    fn binary(&mut self, op: BinOp, l: &ast::Expr, r: &ast::Expr, span: Span, exp: Option<&Ty>) -> ir::Expr {
        // `opt == None` and `opt != None` work for any optional, comparable or not.
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let none_on = |e: &ast::Expr| matches!(&e.kind, ast::ExprKind::Name(n) if n.name == "None");
            if none_on(r) || none_on(l) {
                let other = if none_on(r) { l } else { r };
                let v = self.expr(other, None);
                if let Ty::Option(_) = &v.ty {
                    let b = if op == BinOp::Eq { Builtin::IsNone } else { Builtin::IsSome };
                    return self.mk(K::Builtin(b, vec![ir::Arg { expr: v, mode: ParamMode::Read }]), Ty::Bool, span);
                }
                if v.ty.is_poison() {
                    return ir::Expr::poison(span);
                }
                // `mode == None` with a variant `None` of `mode`'s enum (section 9.2).
                let none = if none_on(r) { r } else { l };
                if let (ast::ExprKind::Name(id), [t]) = (&none.kind, self.implicit_targets("None", Some(&v.ty)).as_slice()) {
                    let t = t.clone();
                    if t == v.ty && self.comparable(&t) {
                        let n = self.implicit_value(t, id, none.span);
                        let (a, b) = if none_on(r) { (v, n) } else { (n, v) };
                        return self.mk(K::Binary(op, Box::new(a), Box::new(b)), Ty::Bool, span);
                    }
                }
                let shown = self.show(&v.ty);
                self.err(Diagnostic::new("E0104", format!("only an optional can be `None`, and this is `{}`", shown), other.span, "this always has a value"));
                return ir::Expr::poison(span);
            }
        }
        match op {
            BinOp::And | BinOp::Or => {
                let a = self.expr_as(l, &Ty::Bool);
                let b = self.expr_as(r, &Ty::Bool);
                self.mk(K::Binary(op, Box::new(a), Box::new(b)), Ty::Bool, span)
            }
            BinOp::Coalesce => {
                let a = self.expr(l, None);
                let inner = match &a.ty {
                    Ty::Option(t) | Ty::Result(t, _) => (**t).clone(),
                    Ty::Poison => return ir::Expr::poison(span),
                    other => {
                        let shown = self.show(other);
                        self.err(Diagnostic::new(
                            "E0104",
                            format!("`??` needs an optional or a `Result` on its left, found `{}`", shown),
                            l.span,
                            "this always has a value",
                        ));
                        return ir::Expr::poison(span);
                    }
                };
                let b = self.expr_as(r, &inner);
                let owned = self.is_owned(&inner);
                // A right side that never gives a value (`?? return`, `?? panic(...)`) leaves
                // the value to the left side.
                let never = b.ty == Ty::Never;
                let borrow = owned && (self.category(&a) != Cat::Owned || (!never && self.category(&b) != Cat::Owned));
                let (a, b) = if borrow || !owned || never { (a, b) } else { (self.consume(a), self.consume(b)) };
                let a = if never && owned && !borrow { self.consume(a) } else { a };
                let a = if !borrow && !owned { a } else { a };
                self.mk(K::Coalesce(Box::new(a), Box::new(b), borrow), inner, span)
            }
            _ => {
                // The operands have the value's type: a `Result<i64>` or `i64?` expected of `a * b`
                // is an `i64` made into one afterwards.
                let before = self.diags.len();
                let (mut a, mut b) = if op.is_comparison() { self.unify_operands(l, r, None, true) } else { self.unify_operands(l, r, exp.map(literal_target), true) };
                // An operand already reported is the one problem (SPEC.md section 18, rule 1).
                if a.ty.is_poison() || b.ty.is_poison() || self.diags.len() > before {
                    return ir::Expr::poison(span);
                }
                // Text compares as text whether owned or viewed.
                if op.is_comparison() {
                    if a.ty == Ty::String {
                        a = self.coerce(a, &Ty::Str);
                    }
                    if b.ty == Ty::String {
                        b = self.coerce(b, &Ty::Str);
                    }
                }
                let shifts = matches!(op, BinOp::Shl | BinOp::Shr);
                if a.ty != b.ty && !(shifts && a.ty.is_int() && b.ty.is_int()) {
                    let lt = self.show(&a.ty);
                    let rt = self.show(&b.ty);
                    let side = |c: &Self, e: &ir::Expr, t: &str| match c.box_copy_hint(e) {
                        Some(h) => format!("this is {} `{}`: {}", article(t), t, h),
                        None => format!("this is {} `{}`", article(t), t),
                    };
                    let mut d = Diagnostic::new("E0104", format!("`{}` needs two values of the same type, found `{}` and `{}`", op.text(), lt, rt), r.span, side(self, &b, &rt))
                        .related(l.span, side(self, &a, &lt));
                    if a.ty.is_numeric() && b.ty.is_numeric() {
                        // To the type that holds more: a conversion the other way loses a part.
                        let (side, at, to) = if holds_more(&b.ty, &a.ty) { ("left", l.span, rt) } else { ("right", r.span, lt) };
                        let to = format!(" as {}", to);
                        d = d.suggestion(format!("convert the {} side: {}", side, self.add_after(at, &to)), self.src.with_suffix(at, &to).1);
                    }
                    self.err(d);
                    return ir::Expr::poison(span);
                }
                let t = a.ty.clone();
                let ok = match op {
                    BinOp::Eq | BinOp::Ne => self.comparable(&t),
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => self.orderable(&t),
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => t.is_numeric(),
                    BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap | BinOp::Shl | BinOp::Shr | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => t.is_int(),
                    _ => false,
                };
                if !ok {
                    let shown = self.show(&t);
                    if let Ty::Param(p) = t {
                        let need = if op.is_comparison() && !matches!(op, BinOp::Eq | BinOp::Ne) { "Ord" } else { "Eq" };
                        if op.is_comparison() {
                            let decl = self.tparams[p as usize].span;
                            let has_bounds = !self.tparams[p as usize].decl.is_empty();
                            let at = match self.tparams[p as usize].decl.last() {
                                Some(b) => b.span().hi,
                                None => decl.hi,
                            };
                            let insert = if has_bounds { format!(" + {}", need) } else { format!(": {}", need) };
                            let line = self.line_of(decl);
                            self.err(
                                Diagnostic::new("E0130", format!("`{}` may not support `{}`", shown, op.text()), span, format!("`{}` is not required to implement `{}`", shown, need))
                                    .related(decl, "declared here")
                                    .suggestion(format!("require it: add `{}` after `{}` on line {}", insert.trim_start(), shown, line), vec![edit(Span::empty_at(at), insert)]),
                            );
                            return ir::Expr::poison(span);
                        }
                    }
                    let hint = match op {
                        BinOp::Add if t == Ty::Str => "build text with interpolation: \"{a}{b}\"".to_string(),
                        BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap => "wrapping arithmetic needs integers".to_string(),
                        _ => format!("`{}` does not support `{}`", shown, op.text()),
                    };
                    self.err(Diagnostic::new("E0104", format!("`{}` cannot be used on `{}`", op.text(), shown), span, hint));
                    return ir::Expr::poison(span);
                }
                // Arithmetic on constants is worked out now, and a bug in it is an error rather
                // than a trap (SPEC.md section 6).
                if let (Ty::Int(k), Some(x), Some(y)) = (&t, const_int(&a), const_int(&b)) {
                    if let Err(problem) = fold_int(op, x, y, *k) {
                        let text = self.text(span).to_string();
                        self.err(Diagnostic::new("E0105", format!("`{}` {}", text, problem.0), span, problem.1));
                        return ir::Expr::poison(span);
                    }
                }
                let rt = if op.is_comparison() { Ty::Bool } else { t };
                self.mk(K::Binary(op, Box::new(a), Box::new(b)), rt, span)
            }
        }
    }

    fn contains_fn(&self, t: &Ty) -> bool {
        self.contains_fn_in(t, &mut HashSet::new())
    }

    fn contains_fn_in(&self, t: &Ty, seen: &mut HashSet<usize>) -> bool {
        match t {
            Ty::Fn(..) | Ty::Task(_) => true,
            // Copying a handle does not copy what it points at.
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) => self.contains_fn_in(e, seen),
            Ty::Result(a, b) | Ty::Map(a, b) => self.contains_fn_in(a, seen) || self.contains_fn_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.contains_fn_in(t, seen)),
            Ty::Struct(id) => seen.insert(*id) && self.structs[*id].fields.iter().any(|f| self.contains_fn_in(&f.ty, seen)),
            Ty::Enum(id) => seen.insert(usize::MAX - *id) && self.enums[*id].variants.iter().any(|v| v.fields.iter().any(|f| self.contains_fn_in(&f.ty, seen))),
            _ => false,
        }
    }

    /// Whether a struct or enum declares `drop`.
    fn has_drop(&self, t: &Ty) -> bool {
        match t {
            Ty::Struct(id) => self.structs[*id].methods.contains_key("drop"),
            Ty::Enum(id) => self.enums[*id].methods.contains_key("drop"),
            _ => false,
        }
    }

    /// Why a value of `t` cannot be copied, if it cannot: it holds a closure or a task, or a
    /// value of a type with `drop` and no `copy`. A `shared` handle is copied as a handle.
    fn no_copy(&self, t: &Ty) -> Option<NoCopy> {
        if self.contains_fn(t) {
            return Some(NoCopy::Fn);
        }
        self.drop_inside(t, &mut HashSet::new()).map(NoCopy::Drop)
    }

    fn uncopyable(&self, t: &Ty) -> bool {
        self.no_copy(t).is_some()
    }

    /// The first type with `drop` and without `copy` that a value of `t` holds.
    fn drop_inside(&self, t: &Ty, seen: &mut HashSet<usize>) -> Option<String> {
        match t {
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) => self.drop_inside(e, seen),
            Ty::Result(a, b) | Ty::Map(a, b) => self.drop_inside(a, seen).or_else(|| self.drop_inside(b, seen)),
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.drop_inside(t, seen)),
            Ty::Struct(id) => {
                if !seen.insert(*id) {
                    return None;
                }
                let s = &self.structs[*id];
                if s.methods.contains_key("drop") {
                    return if s.methods.contains_key("copy") { None } else { Some(self.show(t)) };
                }
                s.fields.iter().find_map(|f| self.drop_inside(&f.ty, seen))
            }
            Ty::Enum(id) => {
                if !seen.insert(usize::MAX - *id) {
                    return None;
                }
                let e = &self.enums[*id];
                if e.methods.contains_key("drop") {
                    return if e.methods.contains_key("copy") { None } else { Some(self.show(t)) };
                }
                e.variants.iter().find_map(|v| v.fields.iter().find_map(|f| self.drop_inside(&f.ty, seen)))
            }
            _ => None,
        }
    }

    /// The error for copying a value of `t`, which cannot be copied; `label` says where the copy
    /// would be made.
    fn no_copy_error(&self, t: &Ty, span: Span, label: impl Into<String>) -> Diagnostic {
        let shown = self.show(t);
        match self.no_copy(t) {
            Some(NoCopy::Drop(d)) if d == shown => Diagnostic::new("E0311", format!("`{}` cannot be copied because it has `drop`", shown), span, label),
            Some(NoCopy::Drop(d)) => Diagnostic::new("E0311", format!("`{}` cannot be copied because it holds a `{}`, which has `drop`", shown, d), span, label),
            _ => Diagnostic::new("E0138", format!("`{}` cannot be copied because it holds a closure or a task", shown), span, label),
        }
    }

    /// Asks a question about a struct or enum that may contain itself (through a `Box`): while
    /// it is being answered, the type is assumed to have the property.
    fn guarded(&self, key: (u8, usize), f: impl FnOnce() -> bool) -> bool {
        if !self.visiting.borrow_mut().insert(key) {
            return true;
        }
        let r = f();
        self.visiting.borrow_mut().remove(&key);
        r
    }

    fn orderable(&self, t: &Ty) -> bool {
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Str | Ty::String | Ty::Poison => true,
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) => self.orderable(e),
            Ty::Tuple(ts) => ts.iter().all(|t| self.orderable(t)),
            Ty::Struct(id) => self.guarded((0, *id), || self.structs[*id].fields.iter().all(|f| self.orderable(&f.ty))),
            Ty::Enum(id) => self.guarded((1, *id), || self.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| self.orderable(&f.ty)))),
            Ty::Param(p) => self.tparams[*p as usize].bounds.contains(&Bound::Ord),
            Ty::Shared(e, _) => self.orderable(e),
            _ => false,
        }
    }

    /// Whether a value of `t` holds no `shared` handle, for `__same_props`.
    fn free_of_shared(&self, t: &Ty) -> bool {
        match t {
            Ty::Shared(..) => false,
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) => self.free_of_shared(e),
            Ty::Result(a, b) => self.free_of_shared(a) && self.free_of_shared(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.free_of_shared(t)),
            Ty::Struct(id) => self.guarded((4, *id), || self.structs[*id].fields.iter().all(|f| self.free_of_shared(&f.ty))),
            Ty::Enum(id) => self.guarded((5, *id), || self.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| self.free_of_shared(&f.ty)))),
            _ => true,
        }
    }

    fn comparable(&self, t: &Ty) -> bool {
        match t {
            Ty::Void | Ty::Never | Ty::Range(_) | Ty::Any(_) | Ty::Fn(..) | Ty::Iter(_) | Ty::Weak(..) | Ty::Task(_) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_) | Ty::Map(..) | Ty::Set(_) | Ty::CNamed(_) => false,
            Ty::Shared(e, _) => self.comparable(e),
            Ty::Param(p) => self.tparams[*p as usize].bounds.iter().any(|b| matches!(b, Bound::Eq | Bound::Ord | Bound::Hash)),
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) => self.comparable(e),
            Ty::Result(a, b) => self.comparable(a) && self.comparable(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.comparable(t)),
            Ty::Struct(id) => self.guarded((0, *id), || self.structs[*id].fields.iter().all(|f| self.comparable(&f.ty))),
            Ty::Enum(id) => self.guarded((1, *id), || self.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| self.comparable(&f.ty)))),
            _ => true,
        }
    }

    /// Map keys and set elements: comparable, and not floating point, whose `==` is not an
    /// equivalence (`NaN`).
    fn hashable(&self, t: &Ty) -> bool {
        match t {
            Ty::F32 | Ty::F64 | Ty::Boxed(_) => false,
            Ty::Param(p) => self.tparams[*p as usize].bounds.contains(&Bound::Hash),
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Option(e) => self.hashable(e),
            Ty::Result(a, b) => self.hashable(a) && self.hashable(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.hashable(t)),
            Ty::Struct(id) => self.guarded((0, *id), || self.structs[*id].fields.iter().all(|f| self.hashable(&f.ty))),
            Ty::Enum(id) => self.guarded((1, *id), || self.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| self.hashable(&f.ty)))),
            Ty::Shared(..) => false,
            other => self.comparable(other),
        }
    }

    fn check_key(&mut self, t: &Ty, span: Span, what: &str) {
        if t.is_poison() || self.hashable(t) {
            return;
        }
        let shown = self.show(t);
        let why = if !self.comparable(t) {
            "it cannot be compared with `==`"
        } else {
            "it cannot be hashed: floating-point numbers (because of `NaN`), boxes and `shared` handles are not keys"
        };
        self.err(Diagnostic::new("E0130", format!("`{}` cannot be {}", shown, what), span, why));
    }

    /// A type that memory is allocated for: C structs are allowed, since C knows their size.
    fn pointee_type(&mut self, t: &ast::TypeExpr) -> Ty {
        match t {
            ast::TypeExpr::Qualified(m, n, a, s) if self.c_aliases.contains_key(&m.name) && a.is_empty() => self.c_type_name(m, n, *s, true),
            _ => self.resolve_type(t),
        }
    }

    /// `value.field` on a C struct or union the headers define, by its C spelling. The field's
    /// index counts only the fields Uni can reach, as `ir::Program::c_records` lists them.
    fn c_field(&mut self, b: ir::Expr, spelling: &str, name: &ast::Ident, span: Span) -> ir::Expr {
        let shown = format!("c.{}", crate::types::c_display(spelling));
        let Some(rec) = self.c_record(spelling) else {
            self.err(Diagnostic::new("E0606", format!("`{}` is a C struct the headers only declare, so its fields are unknown", shown), name.span, "C does not know its fields either"));
            return ir::Expr::poison(span);
        };
        let mut i = 0;
        let mut found: Option<Result<(usize, Ty), String>> = None;
        for (f, t) in &rec.fields {
            match t {
                Ok(t) => {
                    if *f == name.name {
                        found = Some(Ok((i, t.clone())));
                        break;
                    }
                    i += 1;
                }
                Err(why) if *f == name.name => {
                    found = Some(Err(why.clone()));
                    break;
                }
                Err(_) => {}
            }
        }
        let names: Vec<(String, Option<Span>)> = rec.fields.iter().map(|(f, _)| (f.clone(), None)).collect();
        match found {
            Some(Ok((i, t))) => self.mk(K::Field(Box::new(b), i), t, span),
            Some(Err(why)) => {
                self.err(Diagnostic::new("E0603", format!("the field `{}` of `{}` cannot be used from Uni", name.name, shown), name.span, why));
                ir::Expr::poison(span)
            }
            None => {
                let mut d = Diagnostic::new("E0103", format!("`{}` has no field `{}`", shown, name.name), name.span, "unknown field");
                if let Some((best, _)) = closest(&name.name, &names) {
                    d = d.suggestion(format!("change `{}` to `{}`", name.name, best), vec![edit(name.span, best.clone())]);
                }
                self.err(d);
                ir::Expr::poison(span)
            }
        }
    }

    /// `c.CGRect { origin: o, size: s }`: a C struct the headers define. A field left out is
    /// zero, as in C. The values are worked out in the order they are written (SPEC.md section
    /// 6), so the literal is a block that fills a zeroed value one field at a time.
    fn c_struct_lit(&mut self, m: &ast::Ident, n: &ast::Ident, fields: &[(ast::Ident, ast::Expr)], span: Span) -> ir::Expr {
        let t = self.c_type_name(m, n, n.span, false);
        let Ty::CNamed(spelling) = t.clone() else {
            if !t.is_poison() {
                self.err(Diagnostic::new("E0101", format!("`{}.{}` is not a struct", m.name, n.name), n.span, "a struct literal needs a struct type"));
            }
            for (_, v) in fields {
                self.expr(v, None);
            }
            return ir::Expr::poison(span);
        };
        let zero = self.mk(K::Empty, t.clone(), span);
        if fields.is_empty() {
            return zero;
        }
        let id = self.lift_local(t.clone(), LocalKind::Owning, span);
        self.cur.locals[id].mutable = true;
        let mut stmts = vec![ir::Stmt::Let { local: id, init: zero }];
        let mut seen: HashSet<String> = HashSet::new();
        for (fname, v) in fields {
            if !seen.insert(fname.name.clone()) {
                self.err(Diagnostic::new("E0112", format!("field `{}` is given twice", fname.name), fname.span, "given again here"));
                self.expr(v, None);
                continue;
            }
            let base = self.mk(K::Local(id), t.clone(), span);
            let place = self.c_field(base, &spelling, fname, fname.span);
            if place.ty.is_poison() {
                self.expr(v, None);
                continue;
            }
            let ft = place.ty.clone();
            let x = self.expr_as(v, &ft);
            stmts.push(ir::Stmt::Assign { place, op: None, value: x, span: v.span });
        }
        let tail = self.mk(K::Local(id), t.clone(), span);
        self.mk(K::Block(Box::new(ir::Block { stmts }), Some(Box::new(tail))), t, span)
    }

    /// `c.name` in a type. A C struct the headers only declare, without its fields, is used
    /// behind a pointer.
    fn c_type_name(&mut self, m: &ast::Ident, n: &ast::Ident, span: Span, behind_pointer: bool) -> Ty {
        if !self.c_aliases.contains_key(&m.name) {
            self.err(Diagnostic::new("E0501", format!("`{}` is not an imported module", m.name), m.span, "types from other modules are not supported yet; C types need `import c \"header.h\"`"));
            return Ty::Poison;
        }
        match self.c_item(n) {
            Some(crate::cimport::CItem::Type(t)) => {
                if let Ty::CNamed(spelling) = &t {
                    if !behind_pointer && self.c_record(spelling).is_none() {
                        self.err(Diagnostic::new(
                            "E0606",
                            format!("`{}.{}` is a C struct the headers only declare, so Uni uses it behind a pointer", m.name, n.name),
                            span,
                            format!("C does not know its fields or size; write `*{}.{}` for a pointer to it", m.name, n.name),
                        ));
                        return Ty::Poison;
                    }
                }
                t
            }
            Some(_) => {
                self.err(Diagnostic::new("E0101", format!("`{}.{}` is not a type", m.name, n.name), span, "a function or constant from the header"));
                Ty::Poison
            }
            None => Ty::Poison,
        }
    }

    /// The name of a C namespace (`c`, or its `as` name) if `base` is one.
    fn c_namespace(&self, base: &ast::Expr) -> Option<String> {
        match &base.kind {
            ast::ExprKind::Name(n) if self.c_aliases.contains_key(&n.name) && self.lookup_local(&n.name).is_none() => Some(n.name.clone()),
            _ => None,
        }
    }

    /// Where `import c "header.h"` looks for a header of the program's own: beside it.
    fn c_include_dir(&self) -> std::path::PathBuf {
        let dir = std::path::Path::new(&self.src.path).parent().map(|d| d.to_path_buf()).unwrap_or_default();
        if dir.as_os_str().is_empty() {
            std::path::PathBuf::from(".")
        } else {
            dir
        }
    }

    /// Everything the imported headers declare, for editors.
    fn c_catalog(&mut self) -> Option<std::sync::Arc<crate::c_catalog::Catalog>> {
        let ix = self.index.clone()?;
        if ix.borrow().c_catalog.is_none() {
            let catalog = crate::c_catalog::catalog(&self.c_headers, &self.c_include_dir());
            ix.borrow_mut().c_catalog = Some(catalog);
        }
        let catalog = ix.borrow().c_catalog.clone();
        catalog
    }

    /// A use of what the headers declare as `name`, shown as Uni sees it.
    fn index_c(&mut self, name: &ast::Ident, item: &crate::cimport::CItem) {
        let Some(catalog) = self.c_catalog() else { return };
        let decl = catalog.decls.get(&name.name);
        let alias = self.c_aliases.keys().min().cloned().unwrap_or_else(|| "c".to_string());
        let (kind, hover) = match item {
            crate::cimport::CItem::Func { params, ret, variadic } => {
                let names = decl.and_then(|d| d.params.clone()).unwrap_or_default();
                let mut ps: Vec<String> = params
                    .iter()
                    .enumerate()
                    .map(|(i, t)| match names.get(i).cloned().flatten() {
                        Some(n) => format!("{}: {}", crate::c_catalog::param_name(&n), self.show(t)),
                        None => self.show(t),
                    })
                    .collect();
                if *variadic {
                    ps.push("...".to_string());
                }
                let ret = if *ret == Ty::Void { String::new() } else { format!(": {}", self.show(ret)) };
                (IxKind::Function, format!("fn {}.{}({}){}", alias, name.name, ps.join(", "), ret))
            }
            crate::cimport::CItem::Value(t) => {
                let var = decl.map(|d| d.kind == IxKind::Variable).unwrap_or(false);
                (if var { IxKind::Variable } else { IxKind::Constant }, format!("{} {}.{}: {}", if var { "var" } else { "const" }, alias, name.name, self.show(t)))
            }
            crate::cimport::CItem::Type(t) => {
                let shown = self.show(t);
                let kind = decl.map(|d| d.kind).filter(|k| *k == IxKind::Enum).unwrap_or(IxKind::Struct);
                (kind, if shown == name.name || shown == format!("{}.{}", alias, name.name) { format!("type {}.{}", alias, name.name) } else { format!("type {}.{} = {}", alias, name.name, shown) })
            }
        };
        if let Some(ix) = &self.index {
            ix.borrow_mut().c_uses.push(crate::index::CUse { span: name.span, name: name.name.clone(), kind, hover });
        }
    }

    /// What the imported headers declare as `name`, reading them the first time.
    fn c_item(&mut self, name: &ast::Ident) -> Option<crate::cimport::CItem> {
        if self.c_items.is_none() {
            let mut names = vec![];
            for alias in self.c_aliases.keys() {
                for n in crate::cimport::names_used(&self.src.text, alias) {
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
            match crate::cimport::probe(&self.c_headers, &names, &self.c_include_dir()) {
                Ok(items) => self.c_items = Some(items),
                Err(msg) => {
                    let at = self.c_aliases.values().next().copied().unwrap_or(name.span);
                    self.err(Diagnostic::new("E0604", msg, at, "imported here"));
                    self.c_items = Some(Default::default());
                    return None;
                }
            }
        }
        match self.c_items.as_ref().unwrap().items.get(&name.name).cloned() {
            Some(Ok(item)) => {
                self.index_c(name, &item);
                Some(item)
            }
            Some(Err(why)) => {
                self.err(Diagnostic::new("E0603", format!("`{}` cannot be used from Uni", name.name), name.span, why));
                None
            }
            None => {
                if !self.diags.iter().any(|d| d.code == "E0604") {
                    self.err(Diagnostic::new("E0603", format!("the imported C headers do not declare `{}`", name.name), name.span, "not found"));
                }
                None
            }
        }
    }

    /// `c.name(args)`: a call to a C function, written as it is in C.
    fn c_call(&mut self, name: &ast::Ident, args: &[ast::Arg], span: Span) -> ir::Expr {
        let item = self.c_item(name);
        let Some(item) = item else {
            for a in args {
                self.expr(&a.value, None);
            }
            return ir::Expr::poison(span);
        };
        let crate::cimport::CItem::Func { params, ret, variadic } = item else {
            self.err(Diagnostic::new("E0101", format!("`{}` is not a C function", name.name), name.span, "it cannot be called"));
            return ir::Expr::poison(span);
        };
        self.need_unsafe("calling a C function", span);
        if args.len() < params.len() || (args.len() > params.len() && !variadic) {
            self.arity_error(&format!("`{}`", name.name), params.len(), args.len(), span);
            return ir::Expr::poison(span);
        }
        let mut out = vec![];
        for (i, a) in args.iter().enumerate() {
            self.no_named(a);
            let x = match params.get(i) {
                Some(t) => self.expr_as(&a.value, t),
                None => {
                    let x = self.expr(&a.value, None);
                    if !matches!(x.ty, Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Ptr(_) | Ty::Poison) {
                        let shown = self.show(&x.ty);
                        self.err(Diagnostic::new("E0605", format!("`{}` cannot be passed to C", shown), a.value.span, "pass numbers, `bool` or raw pointers; `text.to_c().ptr` gives a C string"));
                    }
                    x
                }
            };
            out.push(ir::Arg { expr: x, mode: ParamMode::Read });
        }
        self.mk(K::CCall(name.name.clone(), out), ret, span)
    }

    /// What C takes and returns by value (SPEC.md section 14): numbers, `bool`, raw pointers,
    /// C function pointers, the structs a C header defines and `extern struct`s.
    fn c_compatible(&self, t: &Ty) -> bool {
        match t {
            Ty::Int(_) | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Char | Ty::Ptr(_) | Ty::CFn(..) | Ty::Poison => true,
            Ty::CNamed(n) => self.c_record(n).is_some(),
            Ty::Struct(id) => self.structs[*id].decl.is_extern,
            _ => false,
        }
    }

    /// A struct or union the imported C headers define, by its C spelling.
    fn c_record(&self, spelling: &str) -> Option<&crate::cimport::CRecord> {
        self.c_items.as_ref().and_then(|p| p.records.get(spelling))
    }

    /// Reports E0605 when `what` (a C function, a function C calls, or an `extern struct`)
    /// cannot `verb` (take, return or hold) a `t`. Only a function may return nothing.
    fn c_type_check(&mut self, t: &Ty, span: Span, what: &str, verb: &str) {
        if self.c_compatible(t) || (verb == "return" && *t == Ty::Void) {
            return;
        }
        let shown = self.show(t);
        self.err(Diagnostic::new(
            "E0605",
            format!("{} cannot {} `{}`", what, verb, shown),
            span,
            "C takes numbers, `bool`, raw pointers, `extern fn` pointers and C structs (a header's, or an `extern struct`), by value",
        ));
    }

    /// `__objc<R>(c"op", args...)`: a call into the Objective-C runtime, as the classes
    /// `objc.rs` writes make it (`send:SELECTOR`, `super:CLASS/SELECTOR`, `class:NAME`,
    /// `sel:SELECTOR`, `fields:CLASS`, `set_fields:CLASS`, `rt:FUNCTION`). It takes and
    /// returns what a C function does, and needs `unsafe`.
    fn objc_intrinsic(&mut self, targs: &[ast::TypeExpr], args: &[ast::Arg], span: Span) -> ir::Expr {
        if targs.len() != 1 {
            self.err(Diagnostic::new("E0115", format!("`__objc` takes 1 type argument, found {}", targs.len()), span, "as in `__objc<*void>(c\"send:init\", object)`"));
            return ir::Expr::poison(span);
        }
        let ret = self.resolve_type(&targs[0]);
        self.need_unsafe("calling the Objective-C runtime", span);
        let Some(first) = args.first() else {
            self.err(Diagnostic::new("E0115", "`__objc` needs an operation", span, "as in `__objc<*void>(c\"send:init\", object)`"));
            return ir::Expr::poison(span);
        };
        let ast::ExprKind::CStr(op) = &first.value.kind else {
            self.err(Diagnostic::new("E0115", "the operation of `__objc` is a `c\"...\"` literal", first.value.span, "as in `c\"send:init\"`"));
            return ir::Expr::poison(span);
        };
        let known = ["send:", "super:", "class:", "sel:", "fields:", "set_fields:", "rt:", "loop:turn", "loop:fd", "has:apple"];
        if !known.iter().any(|k| op.starts_with(k)) {
            self.err(Diagnostic::new("E0115", format!("`{}` is not an operation of `__objc`", op), first.value.span, "send:, super:, class:, sel:, fields:, set_fields:, rt:, loop:turn, loop:fd or has:apple"));
        }
        // A host's event loop turns the program's: the runtime that has it comes along.
        if op.starts_with("loop:") {
            self.uses_async = true;
        }
        self.c_type_check(&ret, targs[0].span(), "`__objc`", "return");
        let mut out = vec![ir::Arg { expr: self.mk(K::CStr(op.clone()), Ty::Ptr(Box::new(Ty::Int(IntKind::U8))), first.value.span), mode: ParamMode::Read }];
        for a in &args[1..] {
            let v = self.expr(&a.value, None);
            let v = self.unbox(v);
            if !v.ty.is_poison() {
                self.c_type_check(&v.ty, a.value.span, "`__objc`", "take");
            }
            out.push(ir::Arg { expr: v, mode: ParamMode::Read });
        }
        self.mk(K::Builtin(Builtin::Objc, out), ret, span)
    }

    /// Reports E0601 unless the code is inside `unsafe`.
    fn need_unsafe(&mut self, what: &str, span: Span) -> bool {
        if self.cur.unsafe_ok {
            return true;
        }
        self.err(Diagnostic::new("E0601", format!("{} needs `unsafe`", what), span, "put it inside an `unsafe { }` block, or in an `unsafe fn`"));
        false
    }

    /// The form a map key or set element is looked up by: `str` for `String`.
    fn lookup_ty(t: &Ty) -> Ty {
        if *t == Ty::String {
            Ty::Str
        } else {
            t.clone()
        }
    }

    fn cast(&mut self, x: &ast::Expr, t: &ast::TypeExpr, span: Span) -> ir::Expr {
        let target = self.resolve_type(t);
        if let (ast::ExprKind::Int(text), Ty::Int(_)) = (&x.kind, &target) {
            return self.int_literal(text, false, span, Some(&target));
        }
        let v = self.expr(x, None);
        let v = self.unbox(v);
        if v.ty.is_poison() || target.is_poison() {
            return ir::Expr::poison(span);
        }
        let pointers = matches!((&v.ty, &target), (Ty::Ptr(_), Ty::Ptr(_)) | (Ty::Ptr(_), Ty::Int(IntKind::U64 | IntKind::I64)) | (Ty::Int(IntKind::U64 | IntKind::I64), Ty::Ptr(_)));
        if pointers {
            self.need_unsafe("converting a pointer with `as`", span);
        }
        let ok = pointers
            || (v.ty.is_numeric() && target.is_numeric())
            || (v.ty == Ty::Char && target.is_int())
            || (v.ty.is_int() && target == Ty::Char)
            || v.ty == target;
        if !ok {
            let from = self.show(&v.ty);
            let to = self.show(&target);
            self.err(Diagnostic::new(
                "E0104",
                format!("cannot convert `{}` to `{}` with `as`", from, to),
                span,
                "`as` converts between numbers, and between integers and `char`",
            ));
            return ir::Expr::poison(span);
        }
        self.mk(K::Cast(Box::new(v)), target, span)
    }

    /// `base?.rest`: on an optional, `None` when `base` is `None` and otherwise `rest` applied to
    /// its value (an optional result is not wrapped again). On anything else, `?` returns early
    /// as usual and `rest` applies to what is left.
    fn chain(&mut self, base: &ast::Expr, try_span: Span, span: Span, rest: impl FnOnce(ast::Expr) -> ast::ExprKind) -> ir::Expr {
        let v = self.expr(base, None);
        let Ty::Option(inner) = v.ty.clone() else {
            let t = self.try_value(v, try_span);
            self.placeholder = Some(t);
            let e = ast::Expr { kind: rest(ast::Expr { kind: ast::ExprKind::Placeholder, span: try_span }), span };
            return self.expr(&e, None);
        };
        let inner = *inner;
        self.push_scope();
        let kind = if self.is_owned(&inner) { LocalKind::View } else { LocalKind::Owning };
        let id = self.hidden_local("opt", inner.clone(), kind, false, base.span);
        let srcs = self.view_sources(&v);
        self.cur.locals[id].sources = srcs;
        self.placeholder = Some(self.mk(K::Local(id), inner, base.span));
        let e = ast::Expr { kind: rest(ast::Expr { kind: ast::ExprKind::Placeholder, span: base.span }), span };
        let body = self.expr(&e, None);
        self.pop_scope();
        if body.ty.is_poison() {
            return ir::Expr::poison(span);
        }
        // A value that lives inside the optional is copied out, as a `match` arm would need.
        let body = if self.is_owned(&body.ty) && self.category(&body) != Cat::Owned && !self.uncopyable(&body.ty) {
            let t = self.owned_version(&body.ty);
            let s = body.span;
            self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: body, mode: ParamMode::Read }]), t, s)
        } else {
            body
        };
        let (body, ty) = match &body.ty {
            Ty::Void => (body, Ty::Void),
            Ty::Option(_) => {
                let t = body.ty.clone();
                (self.consume(body), t)
            }
            t => {
                let ot = Ty::Option(Box::new(t.clone()));
                let b = self.coerce(body, &ot);
                (self.consume(b), ot)
            }
        };
        // No lock is held across an `await`.
        let chain = !has_await(&body);
        let none = if ty == Ty::Void { ir::ArmBody::Block(ir::Block { stmts: vec![] }) } else { ir::ArmBody::Expr(self.mk(K::NoneLit, ty.clone(), span)) };
        let some = if ty == Ty::Void { ir::ArmBody::Block(ir::Block { stmts: vec![ir::Stmt::Expr(body)] }) } else { ir::ArmBody::Expr(body) };
        let m = ir::Match {
            scrut: v,
            arms: vec![ir::Arm { pats: vec![ir::Pat::Some(Box::new(ir::Pat::Bind(id)))], guard: None, body: some }, ir::Arm { pats: vec![ir::Pat::Wild], guard: None, body: none }],
            ty: ty.clone(),
            by_ref: false,
            chain,
        };
        self.mk(K::Match(Box::new(m)), ty, span)
    }

    fn try_expr(&mut self, x: &ast::Expr, span: Span) -> ir::Expr {
        let v = self.expr(x, None);
        self.try_value(v, span)
    }

    fn try_value(&mut self, v: ir::Expr, span: Span) -> ir::Expr {
        if self.cur.infer_ret && self.cur.ret == Ty::Poison {
            // A closure whose return type is not written returns what `?` passes on: a
            // `Result` with the same error, or an optional. Its value type comes later.
            let shape = match &v.ty {
                Ty::Result(_, e) => Some(Ty::Result(Box::new(Ty::Poison), e.clone())),
                Ty::Option(_) => Some(Ty::Option(Box::new(Ty::Poison))),
                _ => None,
            };
            if let Some(t) = shape {
                self.cur.ret = t;
                self.cur.try_span = Some(span);
            }
        }
        let ret = self.cur.ret.clone();
        let mut conv = None;
        let inner = match (&v.ty, &ret) {
            (Ty::Poison, _) | (_, Ty::Poison) => return ir::Expr::poison(span),
            (Ty::Option(t), Ty::Option(_)) => (**t).clone(),
            (Ty::Result(t, e1), Ty::Result(_, e2)) => {
                if e1 != e2 {
                    let (e1, e2) = ((**e1).clone(), (**e2).clone());
                    let Some(c) = self.error_conversion(&e1, &e2, &ret, span) else { return ir::Expr::poison(span) };
                    conv = Some(Box::new(c));
                }
                (**t).clone()
            }
            (Ty::Option(_), _) | (Ty::Result(_, _), _) => {
                let what = if matches!(v.ty, Ty::Option(_)) { "an optional" } else { "a `Result`" };
                let needs = if matches!(v.ty, Ty::Option(_)) { "an optional" } else { "a `Result`" };
                let fname = self.cur.fn_name.clone();
                let mut d = Diagnostic::new(
                    "E0404",
                    format!("`?` on {} needs a function that returns {}", what, needs),
                    span,
                    format!("`{}` does not return {}", fname, needs),
                );
                if let Some(rs) = self.cur.ret_span {
                    d = d.related(rs, "declared return type");
                }
                if matches!((&v.ty, &self.cur.ret), (Ty::Result(..), Ty::Option(_))) {
                    d = d.suggestion(format!("return `None` when it fails: add `.ok()` before the `?` on line {}", self.line_of(span)), vec![edit(Span::empty_at(v.span.hi), ".ok()")]);
                }
                self.err(d);
                return ir::Expr::poison(span);
            }
            (other, _) => {
                let shown = self.show(other);
                // A task is waited for first: `(await t)?`, or with the `_blocking` version
                // of the call outside async code.
                let label = if matches!(other, Ty::Task(_)) {
                    match &v.kind {
                        K::Call(f, _, _, _) if self.blocking_twin(*f).is_some() => format!("a task: `await` it in an async function, or call `{}` outside async code", self.blocking_twin(*f).unwrap_or_default()),
                        _ => "a task: `await` it in an async function".to_string(),
                    }
                } else {
                    "this always has a value".to_string()
                };
                self.err(Diagnostic::new("E0101", format!("`?` needs an optional or a `Result`, found `{}`", shown), span, label));
                return ir::Expr::poison(span);
            }
        };
        let v = self.consume(v);
        self.mk(K::Try(Box::new(v), conv), inner, span)
    }

    /// Gives a closure without a written return type the type of `x`, its first `return`
    /// value or its body. After a `?`, which made it a `Result` or an optional, a plain value
    /// becomes the success value of one, as in a function that declares it.
    fn settle_ret(&mut self, x: ir::Expr, at: Span) -> ir::Expr {
        let t = x.ty.clone();
        let ret = match (&self.cur.ret, &t) {
            (_, t) if t.is_poison() || *t == Ty::Never => t.clone(),
            // An error, before anything says what the success value is: that is left to a
            // later `return`, or is `void`. `settle_errors` gives this its type then.
            (Ty::Result(v, e), t) if **v == Ty::Poison && **e == *t => {
                let rt = self.cur.ret.clone();
                let x = self.consume(x);
                return self.mk(K::Coerce(Coerce::Err, Box::new(x)), rt, at);
            }
            (Ty::Result(_, e1), Ty::Result(_, e2)) if e1 != e2 => {
                let (a, b) = (self.show(e1), self.show(&t));
                let d = Diagnostic::new("E0404", format!("`?` passes on `{}` errors, but the closure returns `{}`", a, b), self.cur.try_span.unwrap_or(at), "this `?`")
                    .related(at, "the closure's value");
                self.err(d);
                // Go on with the value's type, which the rest of the body may rely on.
                self.cur.ret = t;
                return x;
            }
            (Ty::Result(..), Ty::Result(..)) | (Ty::Option(_), Ty::Option(_)) => t.clone(),
            (Ty::Result(_, e), _) => Ty::Result(Box::new(t.clone()), e.clone()),
            (Ty::Option(_), _) => Ty::Option(Box::new(t.clone())),
            _ => t.clone(),
        };
        self.cur.ret = ret.clone();
        self.coerce(x, &ret)
    }

    /// Gives the errors a closure returned before its success type was known (`settle_ret`)
    /// the closure's final return type, `void` for the success value if nothing said otherwise.
    fn settle_errors(&mut self, block: &mut ir::Block) {
        if let Ty::Result(v, e) = self.cur.ret.clone() {
            if *v == Ty::Poison && !e.is_poison() {
                self.cur.ret = Ty::Result(Box::new(Ty::Void), e);
            }
        }
        let ret = self.cur.ret.clone();
        if ret.is_poison() {
            return;
        }
        ir::walk_block_mut(block, &mut |x: &mut ir::Expr| {
            if matches!(x.kind, K::Coerce(Coerce::Err, _)) && x.ty.is_poison() {
                if let (Ty::Result(_, e1), Ty::Result(_, e2)) = (&x.ty, &ret) {
                    if e1 == e2 {
                        x.ty = ret.clone();
                    }
                }
            }
        });
    }

    /// The same for a closure that ends, or returns, without a value: a `?` before makes it
    /// return `Result<void, E>`.
    fn settle_ret_void(&mut self, at: Span) {
        match self.cur.ret.clone() {
            Ty::Result(_, e) => self.cur.ret = Ty::Result(Box::new(Ty::Void), e),
            Ty::Option(_) => {
                self.err(Diagnostic::new("E0404", "`?` on an optional needs a closure that returns an optional", self.cur.try_span.unwrap_or(at), "this closure returns no value"));
                self.cur.ret = Ty::Poison;
            }
            _ => self.cur.ret = Ty::Void,
        }
    }

    /// How `?` turns an error of type `from` into the function's error type `to`: a type that
    /// implements `Display` becomes an `Error` with that text, and a type with a static
    /// `from` taking `from` becomes what it returns. Reports E0121 when there is no way.
    fn error_conversion(&mut self, from: &Ty, to: &Ty, ret: &Ty, span: Span) -> Option<ir::Expr> {
        let leaf = self.mk(K::TryErr, from.clone(), span);
        if *to == Ty::Error {
            if let Some(f) = self.display_method(from) {
                let call = self.direct_call(f, vec![ir::Arg { expr: leaf, mode: ParamMode::Read }], self.owner_subst(from), span);
                return Some(self.mk(K::ErrorNew(Box::new(call)), Ty::Error, span));
            }
        } else if let Some(f) = self.from_function(to, from) {
            self.check_fn_visible(f, span, "`?` converts the error with it");
            let mode = self.fns[f].params[0].mode;
            let arg = if mode == ParamMode::Own { self.mk(K::Move(Box::new(leaf)), from.clone(), span) } else { leaf };
            return Some(self.direct_call(f, vec![ir::Arg { expr: arg, mode }], self.owner_subst(to), span));
        }
        let a = self.show(from);
        let b = self.show(ret);
        let (label, hint) = match (from, to) {
            (Ty::Struct(_) | Ty::Enum(_), Ty::Error) => (
                format!("`{}` does not implement `Display`", a),
                self.type_decl(from).map(|at| (at, format!("add `implements Display` and `fn display(self): String` to `{}`, and `?` will convert it", a))),
            ),
            (_, Ty::Struct(_) | Ty::Enum(_)) => {
                let c = self.show(to);
                (
                    format!("`{}` has no `from` that takes `{}`", c, a),
                    self.type_decl(to).map(|at| (at, format!("add `fn from(own e: {}): {}` to `{}`, and `?` will convert with it", a, c, c))),
                )
            }
            _ => ("the error types differ".to_string(), None),
        };
        let mut d = Diagnostic::new("E0121", format!("`?` cannot pass {} `{}` error to a function that returns `{}`", article(&a), a, b), span, label);
        if let Some(rs) = self.cur.ret_span {
            d = d.related(rs, "declared return type");
        }
        if let Some((at, note)) = hint {
            d = d.related(at, note);
        }
        self.err(d);
        None
    }

    /// Where a struct or enum is declared.
    fn type_decl(&self, t: &Ty) -> Option<Span> {
        match t {
            Ty::Struct(sid) => Some(self.structs[*sid].span),
            Ty::Enum(eid) => Some(self.enums[*eid].span),
            _ => None,
        }
    }

    /// The type arguments of a generic struct or enum instance, for calling its functions.
    fn owner_subst(&self, t: &Ty) -> HashMap<u32, Ty> {
        match t {
            Ty::Struct(sid) => self.struct_subst(*sid),
            Ty::Enum(eid) => self.enum_subst(*eid),
            _ => HashMap::new(),
        }
    }

    /// The `display` method of a type that implements `Display`.
    fn display_method(&self, t: &Ty) -> Option<usize> {
        let (key, methods) = match t {
            Ty::Struct(sid) => ((true, self.structs[*sid].template.as_ref().map(|t| t.0).unwrap_or(*sid)), &self.structs[*sid].methods),
            Ty::Enum(eid) => ((false, self.enums[*eid].template.as_ref().map(|t| t.0).unwrap_or(*eid)), &self.enums[*eid].methods),
            _ => return None,
        };
        if !self.display_types.contains(&key) {
            return None;
        }
        methods.get("display").copied()
    }

    /// The static `from` functions of a struct or enum.
    fn from_functions(&self, t: &Ty) -> Vec<usize> {
        let key = match t {
            Ty::Struct(sid) => (true, self.structs[*sid].template.as_ref().map(|t| t.0).unwrap_or(*sid)),
            Ty::Enum(eid) => (false, self.enums[*eid].template.as_ref().map(|t| t.0).unwrap_or(*eid)),
            _ => return vec![],
        };
        self.froms.get(&key).cloned().unwrap_or_default()
    }

    /// The `from` of type `to` that `?` converts an error of type `from` with: a static
    /// function taking exactly that type, with no type parameters of its own.
    fn from_function(&mut self, to: &Ty, from: &Ty) -> Option<usize> {
        let sub = self.owner_subst(to);
        let owner_params = match to {
            Ty::Struct(sid) => self.structs[self.structs[*sid].template.as_ref().map(|t| t.0).unwrap_or(*sid)].tparams.len(),
            Ty::Enum(eid) => self.enums[self.enums[*eid].template.as_ref().map(|t| t.0).unwrap_or(*eid)].tparams.len(),
            _ => 0,
        };
        for f in self.from_functions(to) {
            let info = &self.fns[f];
            if info.params.len() != 1 || info.params[0].is_self || info.is_async || info.tparams.len() != owner_params {
                continue;
            }
            let (pt, rt) = (info.params[0].ty.clone(), info.ret.clone());
            if self.subst(&pt, &sub) == *from && self.subst(&rt, &sub) == *to {
                return Some(f);
            }
        }
        None
    }

    /// A call the compiler makes itself, with arguments already checked.
    fn direct_call(&mut self, f: usize, args: Vec<ir::Arg>, subst: HashMap<u32, Ty>, span: Span) -> ir::Expr {
        let name = self.fns[f].name.clone();
        if self.fns[f].blocking {
            self.blocking_call(&name, span);
        }
        if self.fns[f].is_unsafe && !self.cur.unsafe_ok {
            self.err(Diagnostic::new("E0602", format!("`{}` is an unsafe function", name), span, "this `?` calls it; convert the error inside an `unsafe { }` block"));
        }
        let targs: Vec<Ty> = self.fns[f].tparams.iter().map(|p| subst.get(p).cloned().unwrap_or(Ty::Param(*p))).collect();
        let ret = self.subst(&self.fns[f].ret.clone(), &subst);
        self.mk(K::Call(f, targs, args, vec![]), ret, span)
    }

    fn block_value(&mut self, b: &ast::Block, exp: Option<&Ty>) -> ir::Expr {
        let span = b.span;
        self.push_scope();
        let mut stmts = vec![];
        let n = b.stmts.len();
        let mut tail = None;
        for (i, s) in b.stmts.iter().enumerate() {
            if i + 1 == n {
                if let ast::Stmt::Expr(e) = s {
                    if !matches!(e.kind, ast::ExprKind::If(_) | ast::ExprKind::Match(_)) || exp.is_some() {
                        let v = self.expr(e, exp);
                        tail = Some(v);
                        continue;
                    }
                }
            }
            self.stmt(s, &mut stmts);
        }
        // A block with statements gives a new value: its last expression moves out, while the
        // block's own variables are still there to move from.
        if !stmts.is_empty() {
            if let Some(t) = tail.take() {
                tail = Some(if self.is_owned(&t.ty) { self.consume(t) } else { t });
            }
        }
        self.pop_scope();
        let block = ir::Block { stmts };
        match tail {
            Some(t) if block.stmts.is_empty() => t,
            Some(t) => {
                let ty = t.ty.clone();
                self.mk(K::Block(Box::new(block), Some(Box::new(t))), ty, span)
            }
            None => {
                let poisoned = matches!(block.stmts.last(), Some(ir::Stmt::Expr(e)) if e.ty.is_poison());
                let ty = if poisoned {
                    Ty::Poison
                } else if always_returns(&block) || matches!(block.stmts.last(), Some(ir::Stmt::Break | ir::Stmt::Continue)) {
                    Ty::Never
                } else {
                    Ty::Void
                };
                self.mk(K::Block(Box::new(block), None), ty, span)
            }
        }
    }

    /// The type of an `if` or `match` value. `lits` tells which branches are a bare number:
    /// with nothing expected, they take the type of the other branches, as in
    /// `if c { 0 } else { small }`.
    fn unify_branches(&mut self, values: Vec<ir::Expr>, lits: &[bool], exp: Option<&Ty>, span: Span) -> (Vec<ir::Expr>, Ty) {
        let ty = match exp {
            Some(t) if !t.is_poison() => t.clone(),
            _ => {
                let typed = values.iter().zip(lits).find(|(v, lit)| v.ty != Ty::Never && !**lit).map(|(v, _)| v.ty.clone());
                typed.or_else(|| values.iter().map(|v| v.ty.clone()).find(|t| *t != Ty::Never)).unwrap_or(Ty::Never)
            }
        };
        let mut out = vec![];
        for (i, mut v) in values.into_iter().enumerate() {
            if exp.is_none() && lits.get(i) == Some(&true) && v.ty != ty {
                match (&v.kind, &ty) {
                    (K::Int(n), Ty::Int(k)) if *n >= k.min() && *n <= k.max() => v.ty = ty.clone(),
                    (K::Float(_), Ty::F32 | Ty::F64) => v.ty = ty.clone(),
                    // `if c { 0 } else { x }` with `x` a float: the literal is one too, when exact.
                    (K::Int(n), Ty::F32) if (*n as f32) as i128 == *n => {
                        v.kind = K::Float(format!("{}.0", n));
                        v.ty = ty.clone();
                    }
                    (K::Int(n), Ty::F64) if (*n as f64) as i128 == *n => {
                        v.kind = K::Float(format!("{}.0", n));
                        v.ty = ty.clone();
                    }
                    _ => {}
                }
            }
            if exp.is_none() && v.ty != ty && v.ty != Ty::Never && !v.ty.is_poison() && !ty.is_poison() && !self.can_coerce(&v.ty, &ty) {
                let a = self.show(&ty);
                let b = self.show(&v.ty);
                self.err(
                    Diagnostic::new("E0101", format!("the branches have different types: `{}` and `{}`", a, b), v.span, if v.ty == Ty::Void { "this gives no value".to_string() } else { format!("this is {} `{}`", article(&b), b) })
                        .related(span, "every branch must give the same type"),
                );
                out.push(v);
                continue;
            }
            let v = self.coerce(v, &ty);
            let v = self.consume(v);
            out.push(v);
        }
        (out, ty)
    }

    fn if_value(&mut self, ifx: &ast::IfExpr, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let cond = match &ifx.cond {
            ast::Cond::Expr(e) => self.expr_as(e, &Ty::Bool),
            ast::Cond::Let { binding, value, kw } => return self.if_const_value(ifx, binding, value, *kw, span, exp),
        };
        let before = self.diags.len();
        let mut then = self.block_value(&ifx.then, exp);
        let then_lit = block_is_literal(&ifx.then);
        // A block of literals that is not a bare number, as `{ 2 * 3 }`, takes its type from
        // the `else` too: it is checked again with it.
        let later = exp.is_none() && !then_lit && untyped_block(&ifx.then) && self.diags.len() == before;
        let mut lits = vec![then_lit, false];
        let els = match &ifx.else_ {
            Some(ast::Else::Block(b)) => {
                lits[1] = block_is_literal(b);
                let e2 = if exp.is_none() && then.ty != Ty::Never && !then_lit && !later { Some(then.ty.clone()) } else { exp.cloned() };
                self.block_value(b, e2.as_ref())
            }
            Some(ast::Else::If(inner)) => {
                let e2 = if exp.is_none() && then.ty != Ty::Never && !then_lit && !later { Some(then.ty.clone()) } else { exp.cloned() };
                self.if_value(inner, inner.span, e2.as_ref())
            }
            None => {
                self.err(Diagnostic::new("E0122", "an `if` used as a value needs an `else`", span, "add `else { ... }` with a value"));
                return ir::Expr::poison(span);
            }
        };
        let else_literals = match &ifx.else_ {
            Some(ast::Else::Block(b)) => untyped_block(b),
            Some(ast::Else::If(inner)) => untyped_if(inner),
            None => true,
        };
        if later && !else_literals && els.ty != Ty::Never && els.ty != then.ty {
            then = self.block_value(&ifx.then, Some(&els.ty));
        }
        let (mut vals, ty) = self.unify_branches(vec![then, els], &lits, exp, span);
        let els = vals.pop().unwrap();
        let then = vals.pop().unwrap();
        self.mk(K::If(Box::new(cond), Box::new(then), Box::new(els)), ty, span)
    }

    /// `if const x = opt { a } else { b }` as a value is `match opt { Some(x) => a, _ => b }`.
    fn if_const_value(&mut self, ifx: &ast::IfExpr, binding: &ast::Binding, value: &ast::Expr, kw: Span, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let Some(els) = &ifx.else_ else {
            self.err(Diagnostic::new("E0122", "an `if` used as a value needs an `else`", span, "add `else { ... }` with a value"));
            return ir::Expr::poison(span);
        };
        let opt = self.expr(value, None);
        match &opt.ty {
            Ty::Option(_) => {}
            Ty::Poison => return ir::Expr::poison(span),
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0101", format!("`if const` needs an optional value, found `{}`", shown), value.span, "this always has a value"));
                return ir::Expr::poison(span);
            }
        }
        fn pattern(b: &ast::Binding) -> ast::Pattern {
            match b {
                ast::Binding::Name(n) => ast::Pattern::Bind(n.clone()),
                ast::Binding::Discard(s) => ast::Pattern::Wild(*s),
                ast::Binding::Tuple(items, s) => ast::Pattern::Tuple(items.iter().map(pattern).collect(), *s),
            }
        }
        let some = ast::Pattern::Variant { name: ast::Ident { name: "Some".into(), span: kw }, args: Some(vec![pattern(binding)]), span: kw.to(binding.span()) };
        let other = match els {
            ast::Else::Block(b) => ast::ArmBody::Block(b.clone()),
            ast::Else::If(inner) => ast::ArmBody::Expr(ast::Expr { kind: ast::ExprKind::If(inner.clone()), span: inner.span }),
        };
        let m = ast::MatchExpr {
            scrutinee: ast::Expr { kind: ast::ExprKind::Placeholder, span: value.span },
            arms: vec![
                ast::Arm { pats: vec![some], guard: None, body: ast::ArmBody::Block(ifx.then.clone()), span: kw.to(ifx.then.span) },
                ast::Arm { pats: vec![ast::Pattern::Wild(kw)], guard: None, body: other, span },
            ],
            head: kw.to(value.span),
        };
        self.placeholder = Some(opt);
        let (m, keep) = self.check_match(&m, Some(exp), span);
        let ty = m.ty.clone();
        let value = self.mk(K::Match(Box::new(m)), ty.clone(), span);
        match keep {
            Some(keep) => self.mk(K::Block(Box::new(ir::Block { stmts: vec![keep] }), Some(Box::new(value))), ty, span),
            None => value,
        }
    }

    /// `mode` is None for a `match` statement, or Some(expected type) for a `match` value.
    ///
    /// When the matched value is a temporary, the arms may take its parts (`Err(e) => Err(e)`):
    /// it is kept in a hidden variable, declared by the statement returned beside the match,
    /// and whatever the arm leaves is dropped with it.
    fn check_match(&mut self, m: &ast::MatchExpr, mode: Option<Option<&Ty>>, span: Span) -> (ir::Match, Option<ir::Stmt>) {
        let mut scrut = self.expr(&m.scrutinee, None);
        let sty = scrut.ty.clone();
        if self.is_owned(&sty) {
            self.no_locked_view(&scrut);
        }
        let mut by_ref = m.arms.iter().any(|a| a.pats.iter().any(pattern_mut_binds));
        if by_ref {
            self.check_mutable(&scrut, m.scrutinee.span, Some("changed by a `mut` binding"));
        }
        let takes = !by_ref && self.is_owned(&sty) && !is_view_type(&sty) && !self.contains_fn(&sty) && self.category(&scrut) == Cat::Owned && m.arms.iter().any(|a| a.pats.iter().any(pattern_binds));
        let mut keep = None;
        if takes {
            let id = self.hidden_local("taken", sty.clone(), LocalKind::Owning, false, scrut.span);
            let sp = scrut.span;
            let place = self.mk(K::Local(id), sty.clone(), sp);
            let init = std::mem::replace(&mut scrut, place);
            keep = Some(ir::Stmt::Let { local: id, init });
            by_ref = true;
        }
        let was_taking = std::mem::replace(&mut self.cur.taking, takes);
        let mut arms = vec![];
        let mut values = vec![];
        let mut lits = vec![];
        let mut first_ty: Option<Ty> = None;
        // Arms of literals that are not bare numbers, as `(6 & 15) * 2`, checked before the
        // type was known: checked again with it, in their own scope, once the arms are.
        let mut untyped: Vec<(usize, Vec<usize>)> = vec![];
        for arm in &m.arms {
            self.push_scope();
            let mut pats = vec![];
            for p in &arm.pats {
                if arm.pats.len() > 1 && pattern_binds(p) {
                    self.err(unsupported("names bound inside `|` alternatives", p.span()));
                }
                pats.push(self.pattern(p, &sty));
            }
            let arm_taking = std::mem::replace(&mut self.cur.taking, false);
            let guard = arm.guard.as_ref().map(|g| self.match_guard(g));
            let body = match mode {
                None => match &arm.body {
                    ast::ArmBody::Expr(e) => {
                        let mut stmts = vec![];
                        self.stmt(&ast::Stmt::Expr(e.clone()), &mut stmts);
                        ir::ArmBody::Block(ir::Block { stmts })
                    }
                    ast::ArmBody::Block(b) => ir::ArmBody::Block(self.block(b)),
                },
                Some(exp) => {
                    let e2 = match (exp, &first_ty) {
                        (Some(t), _) => Some(t.clone()),
                        (None, Some(t)) => Some(t.clone()),
                        _ => None,
                    };
                    let before = self.diags.len();
                    let (v, lit, literals) = match &arm.body {
                        ast::ArmBody::Expr(e) => (self.expr(e, e2.as_ref()), is_bare_number(e), is_untyped_literal(e)),
                        ast::ArmBody::Block(b) => (self.block_value(b, e2.as_ref()), block_is_literal(b), untyped_block(b)),
                    };
                    // Not checked again if it had an error or a warning, which would show twice.
                    let later = e2.is_none() && literals && !lit && self.diags.len() == before;
                    if later {
                        untyped.push((values.len(), self.cur.scopes.last().cloned().unwrap_or_default()));
                    }
                    // A bare number, or an arm of literals, gives no type to the arms after it.
                    if first_ty.is_none() && v.ty != Ty::Never && !lit && !later {
                        first_ty = Some(v.ty.clone());
                    }
                    values.push(v);
                    lits.push(lit);
                    ir::ArmBody::Expr(ir::Expr::poison(arm.span))
                }
            };
            self.pop_scope();
            self.cur.taking = arm_taking;
            arms.push(ir::Arm { pats, guard, body });
        }
        self.cur.taking = was_taking;
        if let (Some(None), Some(t)) = (mode, &first_ty) {
            for (i, scope) in untyped {
                if values[i].ty == *t {
                    continue;
                }
                self.cur.scopes.push(scope);
                values[i] = match &m.arms[i].body {
                    ast::ArmBody::Expr(e) => self.expr(e, Some(t)),
                    ast::ArmBody::Block(b) => self.block_value(b, Some(t)),
                };
                self.pop_scope();
            }
        }
        let mut ty = Ty::Void;
        if let Some(exp) = mode {
            let (vals, t) = self.unify_branches(values, &lits, exp, span);
            for (arm, v) in arms.iter_mut().zip(vals) {
                arm.body = ir::ArmBody::Expr(v);
            }
            ty = t;
        }
        if !sty.is_poison() {
            self.check_exhaustive(&arms, &sty, m.head, span);
        }
        (ir::Match { scrut, arms, ty, by_ref, chain: false }, keep)
    }

    /// `if cond` after an arm's patterns. It reads the bindings and moves nothing: when it is
    /// false, the arms after it still match the same value.
    fn match_guard(&mut self, g: &ast::Expr) -> ir::Expr {
        let mut c = self.expr_as(g, &Ty::Bool);
        let mut moved = None;
        ir::walk_expr_mut(&mut c, &mut |x| {
            if let K::Move(inner) = &x.kind {
                if moved.is_none() {
                    moved = Some((inner.span, inner.ty.clone()));
                }
            }
        });
        if let Some((at, ty)) = moved {
            let text = self.text(at);
            let line = self.line_of(at);
            let mut d = Diagnostic::new("E0140", format!("a `match` guard cannot move `{}`", text), at, "moved here; when the guard is false, the next arms still need it");
            if !self.uncopyable(&ty) {
                d = d.suggestion(format!("make a copy: change `{}` to `{}` on line {}", text, self.src.with_suffix(at, ".copy()").0, line), self.src.with_suffix(at, ".copy()").1);
            }
            self.err(d);
        }
        c
    }

    fn check_exhaustive(&mut self, arms: &[ir::Arm], sty: &Ty, head: Span, whole: Span) {
        // A guarded arm may not run, so it covers nothing.
        let rows: Vec<ir::Pat> = arms.iter().filter(|a| a.guard.is_none()).flat_map(|a| a.pats.iter().cloned()).collect();
        // Only the enums the matched type can hold are described: a program has many enums
        // and many `match`es, and describing all of them for each made checking slow.
        let mut reach = vec![false; self.enums.len()];
        let mut todo = vec![sty.clone()];
        while let Some(t) = todo.pop() {
            match t {
                Ty::Enum(e) if !reach[e] => {
                    reach[e] = true;
                    todo.extend(self.enums[e].variants.iter().flat_map(|v| v.fields.iter().map(|f| f.ty.clone())));
                }
                Ty::Option(a) | Ty::Boxed(a) => todo.push(*a),
                Ty::Result(a, b) => todo.extend([*a, *b]),
                Ty::Tuple(ts) => todo.extend(ts),
                _ => {}
            }
        }
        let layouts = exhaust::TypeInfo {
            enum_variants: self.enums.iter().zip(&reach).map(|(e, r)| if *r { e.variants.iter().map(|v| v.fields.iter().map(|f| f.ty.clone()).collect()).collect() } else { vec![] }).collect(),
            enum_names: self.enums.iter().zip(&reach).map(|(e, r)| if *r { e.variants.iter().map(|v| v.name.clone()).collect() } else { vec![] }).collect(),
        };
        if let Some(w) = exhaust::missing(&rows, sty, &layouts) {
            let shown_ty = self.show(sty);
            let (message, label, related) = match (&w, sty) {
                (exhaust::Witness::Variant(eid, vi, _), Ty::Enum(_)) => {
                    let vname = self.enums[*eid].variants[*vi].name.clone();
                    let text = w.render(&layouts);
                    let _ = vname;
                    (
                        format!("`match` does not handle `{}`", text),
                        format!("every variant of `{}` must be handled", shown_ty),
                        Some((self.enums[*eid].variants[*vi].span, "variant declared here")),
                    )
                }
                (exhaust::Witness::Wild, _) => (
                    format!("`match` does not handle every value of `{}`", shown_ty),
                    "add a `_ =>` arm for the remaining values".to_string(),
                    None,
                ),
                _ => {
                    let text = w.render(&layouts);
                    let rel = w.first_variant().map(|(e, v)| (self.enums[e].variants[v].span, "variant declared here"));
                    (format!("`match` does not handle `{}`", text), format!("every case of `{}` must be handled", shown_ty), rel)
                }
            };
            let label = if arms.iter().any(|a| a.guard.is_some()) { format!("{}; an arm with an `if` guard does not count", label) } else { label };
            let mut d = Diagnostic::new("E0401", message, head, label);
            if let Some((s, n)) = related {
                d = d.related(s, n);
            }
            // Every case still missing, as arms that stop the program, put before the `}`
            // that ends the `match` when it is on a line of its own.
            let text = &self.src.text;
            let close = whole.hi as usize;
            if close > 0 && text.as_bytes()[close - 1] == b'}' {
                let line_start = text[..close - 1].rfind('\n').map(|i| i + 1).unwrap_or(0);
                let indent = &text[line_start..close - 1];
                if indent.chars().all(|c| c == ' ' || c == '\t') && line_start > head.hi as usize {
                    let missing = exhaust::all_missing(&rows, sty, &layouts, 32);
                    let arms: String = missing.iter().map(|w| format!("{}    {} => panic(\"not handled yet\")\n", indent, w.render(&layouts))).collect();
                    let what = if missing.len() == 1 { format!("add an arm for `{}`", missing[0].render(&layouts)) } else { format!("add arms for the {} missing cases", missing.len()) };
                    d = d.suggestion(what, vec![edit(Span::empty_at(line_start as u32), arms)]);
                }
            }
            self.err(d);
        }
    }

    fn pattern(&mut self, p: &ast::Pattern, ty: &Ty) -> ir::Pat {
        if ty.is_poison() {
            // Still declare bindings so the arm body checks.
            if let ast::Pattern::Bind(n) | ast::Pattern::MutBind(n) = p {
                return ir::Pat::Bind(self.new_local(&n.name, Ty::Poison, LocalKind::View, false, n.span, None));
            }
            if let ast::Pattern::Variant { args: Some(args), .. } = p {
                for a in args {
                    self.pattern(a, &Ty::Poison);
                }
            }
            return ir::Pat::Wild;
        }
        // A box is matched by what it holds: `Leaf` against a `Box<Tree>` looks inside it. A
        // name or `_` still stands for the box itself.
        if let Ty::Boxed(inner) = ty {
            if !matches!(**inner, Ty::Any(_)) && !matches!(p, ast::Pattern::Wild(_) | ast::Pattern::Bind(_) | ast::Pattern::MutBind(_)) {
                let inner = (**inner).clone();
                return ir::Pat::Deref(Box::new(self.pattern(p, &inner)));
            }
        }
        let shown = self.show(ty);
        let mismatch = |c: &mut Self, what: &str, span: Span| {
            c.err(Diagnostic::new("E0101", format!("{} cannot match a value of type `{}`", what, shown), span, "pattern of the wrong type"));
            ir::Pat::Wild
        };
        match p {
            ast::Pattern::Wild(_) => ir::Pat::Wild,
            ast::Pattern::Bind(n) => {
                let kind = if self.is_owned(ty) { LocalKind::View } else { LocalKind::Owning };
                let id = self.new_local(&n.name, ty.clone(), kind, false, n.span, None);
                if let Some(d) = self.cur.in_drop.last().cloned() {
                    // A part of a value with `drop` stays where it is: `drop` needs all of it.
                    self.cur.drop_parts.push((id, d));
                } else if self.cur.taking && kind == LocalKind::View && !is_view_type(ty) {
                    // Held through a pointer, so that taking the value empties it where it is.
                    self.cur.locals[id].by_ref = true;
                    self.cur.takeable.push(id);
                }
                ir::Pat::Bind(id)
            }
            // The matched value is reached through a pointer, so the binding changes it in place.
            ast::Pattern::MutBind(n) => {
                let kind = if self.is_owned(ty) { LocalKind::View } else { LocalKind::Owning };
                let id = self.new_local(&n.name, ty.clone(), kind, true, n.span, None);
                self.cur.locals[id].by_ref = true;
                ir::Pat::Bind(id)
            }
            ast::Pattern::Int { text, neg, span } => match ty {
                Ty::Int(k) => {
                    let v = parse_int_literal(text).unwrap_or(0) as i128;
                    let v = if *neg { -v } else { v };
                    if v < k.min() || v > k.max() {
                        self.err(Diagnostic::new("E0105", format!("`{}` does not fit in `{}`", self.text(*span), k.name()), *span, "this case can never match"));
                    }
                    ir::Pat::Int(v)
                }
                _ => mismatch(self, "a number", *span),
            },
            ast::Pattern::Char(c, span) => match ty {
                Ty::Char => ir::Pat::Char(*c),
                Ty::Int(IntKind::U8) if *c < 128 => ir::Pat::Int(*c as i128),
                _ => mismatch(self, "a character", *span),
            },
            ast::Pattern::Str(s, span) => match ty {
                Ty::Str | Ty::String => ir::Pat::Str(s.clone()),
                _ => mismatch(self, "a string", *span),
            },
            ast::Pattern::Bool(b, span) => match ty {
                Ty::Bool => ir::Pat::Bool(*b),
                _ => mismatch(self, "`true` or `false`", *span),
            },
            ast::Pattern::Tuple(items, span) => match ty {
                Ty::Tuple(ts) if ts.len() == items.len() => {
                    let ts = ts.clone();
                    ir::Pat::Tuple(items.iter().zip(ts.iter()).map(|(p, t)| self.pattern(p, t)).collect())
                }
                _ => mismatch(self, "a tuple", *span),
            },
            ast::Pattern::Variant { name, args, span } => {
                let one_arg = |c: &mut Self, args: &Option<Vec<ast::Pattern>>, inner: &Ty| -> ir::Pat {
                    match args {
                        Some(a) if a.len() == 1 => c.pattern(&a[0], inner),
                        None => ir::Pat::Wild,
                        Some(a) => {
                            c.err(Diagnostic::new("E0102", format!("`{}` holds one value, found {} patterns", name.name, a.len()), *span, "expected one pattern"));
                            ir::Pat::Wild
                        }
                    }
                };
                match (ty, name.name.as_str()) {
                    (Ty::Option(inner), "Some") => {
                        let inner = (**inner).clone();
                        ir::Pat::Some(Box::new(one_arg(self, args, &inner)))
                    }
                    (Ty::Option(_), "None") => ir::Pat::None,
                    (Ty::Result(v, _), "Ok") => {
                        let v = (**v).clone();
                        ir::Pat::Ok(Box::new(one_arg(self, args, &v)))
                    }
                    (Ty::Result(_, e), "Err") => {
                        let e = (**e).clone();
                        ir::Pat::Err(Box::new(one_arg(self, args, &e)))
                    }
                    (Ty::Enum(eid), _) => {
                        let eid = *eid;
                        let Some(vi) = self.enums[eid].variants.iter().position(|v| v.name == name.name) else {
                            self.unknown_variant(eid, name);
                            return ir::Pat::Wild;
                        };
                        // A deprecated variant still has to be handled, so a pattern does not warn.
                        self.add_ref_quietly(Sym::Variant(eid, vi), name.span);
                        let ftys: Vec<Ty> = self.enums[eid].variants[vi].fields.iter().map(|f| f.ty.clone()).collect();
                        let dropped = self.has_drop(ty);
                        if dropped {
                            self.cur.in_drop.push(ty.clone());
                        }
                        let sub = match args {
                            None => ftys.iter().map(|_| ir::Pat::Wild).collect(),
                            Some(a) if a.len() == ftys.len() => a.iter().zip(ftys.iter()).map(|(p, t)| self.pattern(p, t)).collect(),
                            Some(a) => {
                                let n = ftys.len();
                                self.err(Diagnostic::new(
                                    "E0102",
                                    format!("`{}` holds {} value{}, found {} pattern{}", name.name, n, if n == 1 { "" } else { "s" }, a.len(), if a.len() == 1 { "" } else { "s" }),
                                    *span,
                                    format!("expected {} pattern{}", n, if n == 1 { "" } else { "s" }),
                                ));
                                ftys.iter().map(|_| ir::Pat::Wild).collect()
                            }
                        };
                        if dropped {
                            self.cur.in_drop.pop();
                        }
                        ir::Pat::Variant { enum_id: eid, index: vi, args: sub }
                    }
                    _ => mismatch(self, &format!("`{}`", name.name), *span),
                }
            }
        }
    }

    fn struct_lit(&mut self, ty: &ast::Expr, fields: &[(ast::Ident, ast::Expr)], span: Span, exp: Option<&Ty>) -> ir::Expr {
        if let ast::ExprKind::Field(base, n) = &ty.kind {
            if let (ast::ExprKind::Name(m), Some(_)) = (&base.kind, self.c_namespace(base)) {
                return self.c_struct_lit(m, n, fields, span);
            }
        }
        let sid = match &ty.kind {
            ast::ExprKind::Name(n) if matches!(self.globals.get(&n.name), Some(Sym::Alias(_))) => match self.type_of_name(ty) {
                Some(Ty::Struct(id)) => id,
                Some(Ty::Poison) => return ir::Expr::poison(span),
                Some(t @ (Ty::Map(..) | Ty::Set(_))) => {
                    let entries: Vec<(ast::Expr, Option<&ast::Expr>)> =
                        fields.iter().map(|(n, v)| (ast::Expr { kind: ast::ExprKind::Name(n.clone()), span: n.span }, Some(v))).collect();
                    let refs: Vec<(&ast::Expr, Option<&ast::Expr>)> = entries.iter().map(|(k, v)| (k, *v)).collect();
                    return self.map_literal(t, &refs, span);
                }
                _ => {
                    self.err(Diagnostic::new("E0101", format!("`{}` is not a struct", n.name), ty.span, "a struct literal needs a struct type"));
                    return ir::Expr::poison(span);
                }
            },
            ast::ExprKind::Field(..) | ast::ExprKind::GenericField(..) => match self.type_of_name(ty) {
                Some(Ty::Struct(id)) => id,
                Some(Ty::Poison) => {
                    for (_, v) in fields {
                        self.expr(v, None);
                    }
                    return ir::Expr::poison(span);
                }
                _ => {
                    self.err(Diagnostic::new("E0101", format!("`{}` is not a struct", self.text(ty.span)), ty.span, "a struct literal needs a struct type"));
                    return ir::Expr::poison(span);
                }
            },
            ast::ExprKind::Name(n) => match self.globals.get(&n.name).copied() {
                Some(Sym::Struct(id)) => {
                    self.add_ref(Sym::Struct(id), n.span);
                    id
                }
                Some(Sym::Enum(_)) => {
                    self.err(Diagnostic::new("E0101", format!("`{}` is an enum; create a variant with `{}.Variant(...)`", n.name, n.name), n.span, "not a struct"));
                    return ir::Expr::poison(span);
                }
                // The built-in `Error` has one field, `message`: `Error { message: m }` is `error(m)`.
                None if n.name == "Error" && fields.len() == 1 && fields[0].0.name == "message" => {
                    let x = self.expr_as(&fields[0].1, &Ty::String);
                    let x = self.consume(x);
                    return self.mk(K::ErrorNew(Box::new(x)), Ty::Error, span);
                }
                _ => {
                    let fake = ast::TypeExpr::Named { name: n.clone(), args: vec![], span: n.span };
                    let t = self.resolve_type(&fake);
                    for (_, v) in fields {
                        self.expr(v, None);
                    }
                    // A type that resolved but is not a struct, such as `String` or `Error` with other
                    // fields, was reported nowhere: the poison then reached code generation.
                    if !matches!(t, Ty::Poison) {
                        let msg = if n.name == "Error" {
                            "`Error` has one field, `message`: write `Error { message: text }` or `error(text)`".to_string()
                        } else {
                            format!("`{}` is not a struct", n.name)
                        };
                        self.err(Diagnostic::new("E0101", msg, ty.span, "a struct literal needs a struct type"));
                    }
                    return ir::Expr::poison(span);
                }
            },
            ast::ExprKind::TypePath { name, args } => {
                let t = ast::TypeExpr::Named { name: name.clone(), args: args.clone(), span: ty.span };
                match self.resolve_type(&t) {
                    Ty::Struct(id) => id,
                    t @ (Ty::Map(..) | Ty::Set(_)) => {
                        // `Map<str, i64> { name: 1 }`: the names are keys.
                        let entries: Vec<(ast::Expr, Option<&ast::Expr>)> =
                            fields.iter().map(|(n, v)| (ast::Expr { kind: ast::ExprKind::Name(n.clone()), span: n.span }, Some(v))).collect();
                        let refs: Vec<(&ast::Expr, Option<&ast::Expr>)> = entries.iter().map(|(k, v)| (k, *v)).collect();
                        return self.map_literal(t, &refs, span);
                    }
                    Ty::Poison => return ir::Expr::poison(span),
                    other => {
                        let shown = self.show(&other);
                        self.err(Diagnostic::new("E0101", format!("`{}` is not a struct", shown), ty.span, "a struct literal needs a struct type"));
                        return ir::Expr::poison(span);
                    }
                }
            }
            _ => {
                self.err(Diagnostic::new("E0101", "expected a struct name before `{`", ty.span, "not a struct"));
                return ir::Expr::poison(span);
            }
        };
        // A generic struct's type arguments come from the expected type, or else from the
        // values of its fields, as a generic enum's do from its payloads (SPEC.md section 8.3).
        let inferred = if self.structs[sid].tparams.is_empty() || self.struct_target_known(sid, exp) { None } else { self.infer_struct_args(sid, fields) };
        let sid = match inferred {
            Some(s) => s,
            None => match self.resolve_template_use(sid, exp, span) {
                Some(s) => s,
                None => return ir::Expr::poison(span),
            },
        };
        // The fields are worked out in the order they are written (SPEC.md section 6), and
        // those left to their defaults after them.
        let mut given: HashMap<String, (Span, ir::Expr)> = HashMap::new();
        let mut written = vec![];
        for (name, value) in fields {
            let Some(fi) = self.structs[sid].fields.iter().position(|f| f.name == name.name) else {
                let candidates: Vec<(String, Option<Span>)> = self.structs[sid].fields.iter().map(|f| (f.name.clone(), Some(f.span))).collect();
                let sname = self.structs[sid].name.clone();
                let mut d = Diagnostic::new("E0103", format!("`{}` has no field `{}`", sname, name.name), name.span, "unknown field");
                if let Some((best, at)) = closest(&name.name, &candidates) {
                    if let Some(at) = at {
                        d = d.related(at, "a similar field is declared here");
                    }
                    let line = self.line_of(name.span);
                    d = d.suggestion(format!("change `{}` to `{}` on line {}", name.name, best, line), vec![edit(name.span, best.clone())]);
                }
                self.err(d);
                self.expr(value, None);
                continue;
            };
            self.add_ref(Sym::Field(sid, fi), name.span);
            self.check_field_visible(sid, fi, name.span);
            if let Some((prev, _)) = given.get(&name.name) {
                let prev = *prev;
                self.err(Diagnostic::new("E0112", format!("field `{}` is given twice", name.name), name.span, "given again here").related(prev, "first given here"));
                continue;
            }
            let fty = self.structs[sid].fields[fi].ty.clone();
            let v = self.expr_as(value, &fty);
            let v = self.consume(v);
            given.insert(name.name.clone(), (name.span, v));
            written.push(fi);
        }
        let mut values = vec![];
        let mut missing = vec![];
        let mut hidden: Vec<(String, Span)> = vec![];
        let nfields = self.structs[sid].fields.len();
        for fi in 0..nfields {
            let fname = self.structs[sid].fields[fi].name.clone();
            if let Some((_, v)) = given.remove(&fname) {
                values.push(v);
            } else if let Some(def) = self.structs[sid].fields[fi].default {
                let fty = self.structs[sid].fields[fi].ty.clone();
                // A default is written where the struct is, and checked there.
                let saved = std::mem::replace(&mut self.cur, Ctx::global());
                let home = self.module_at(def.span);
                let prev = self.enter(home);
                let mut v = self.expr_as(def, &fty);
                self.enter(prev);
                self.cur = saved;
                v.span = span;
                values.push(v);
            } else if let Some(v) = self.event_default(sid, fi, span) {
                // A component's event with no handler: no one hears it.
                values.push(v);
            } else {
                let decl = self.structs[sid].fields[fi].span;
                if !self.member_visible(decl, self.field_public(sid, fi)) {
                    hidden.push((fname.clone(), decl));
                }
                missing.push(fname);
                values.push(ir::Expr::poison(span));
            }
        }
        if !hidden.is_empty() {
            // Fields this module cannot name: only the type's own module can create it.
            let sname = self.structs[sid].decl.name.name.clone();
            let decl = hidden[0].1;
            let list = hidden.iter().map(|(n, _)| format!("`{}`", n)).collect::<Vec<_>>();
            let message = format!(
                "`{}` cannot be created outside module `{}`: {} {} private and {} no default",
                sname,
                self.module_label(decl),
                if list.len() == 1 { format!("its field {}", list[0]) } else { format!("its fields {}", join_and(&list)) },
                if list.len() == 1 { "is" } else { "are" },
                if list.len() == 1 { "has" } else { "have" },
            );
            // Making the field `pub` would not be enough: the literal would still lack it.
            let d = Diagnostic::new("E0508", message, span, "a literal outside the module can give only `pub` fields")
                .related(decl, "declared here without `pub`");
            self.err(d);
            return ir::Expr::poison(span);
        }
        if !missing.is_empty() {
            let sname = self.structs[sid].name.clone();
            let list = missing.iter().map(|m| format!("`{}`", m)).collect::<Vec<_>>();
            let msg = if list.len() == 1 {
                format!("missing field {} in `{}`", list[0], sname)
            } else {
                format!("missing fields {} in `{}`", join_and(&list), sname)
            };
            let decl_span = self.structs[sid].span;
            self.err(Diagnostic::new("E0106", msg, span, "every field without a default must be given").related(decl_span, "declared here"));
            return ir::Expr::poison(span);
        }
        let order = ir::order_of(&written, values.len());
        self.mk(K::StructLit(sid, values, order), Ty::Struct(sid), span)
    }

    fn map_literal(&mut self, t: Ty, entries: &[(&ast::Expr, Option<&ast::Expr>)], span: Span) -> ir::Expr {
        let (k, v) = match &t {
            Ty::Map(k, v) => ((**k).clone(), Some((**v).clone())),
            Ty::Set(e) => ((**e).clone(), None),
            Ty::Poison => return ir::Expr::poison(span),
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0101", format!("`{}` is not a map or set", shown), span, "only maps and sets are written this way"));
                return ir::Expr::poison(span);
            }
        };
        let lk = Self::lookup_ty(&k);
        let mut args = vec![];
        for (key, value) in entries {
            match (&v, value) {
                (Some(vt), Some(value)) => {
                    let kx = self.expr_as(key, &lk);
                    args.push(ir::Arg { expr: kx, mode: ParamMode::Read });
                    let vx = self.expr_as(value, vt);
                    let vx = self.consume(vx);
                    args.push(ir::Arg { expr: vx, mode: ParamMode::Own });
                }
                (None, None) => {
                    let kx = self.expr_as(key, &k);
                    let kx = self.consume(kx);
                    args.push(ir::Arg { expr: kx, mode: ParamMode::Own });
                }
                (Some(_), None) => {
                    self.err(Diagnostic::new("E0101", "a map entry needs a value", key.span, "write `key: value`"));
                    self.expr(key, None);
                }
                (None, Some(value)) => {
                    self.err(Diagnostic::new("E0101", "a set holds values, not `key: value` pairs", value.span, "remove `: ...`, or use a `Map`"));
                    self.expr(key, None);
                    self.expr(value, None);
                }
            }
        }
        self.mk(K::Builtin(Builtin::MapLit, args), t, span)
    }

    fn list_literal(&mut self, items: &[ast::Expr], span: Span, exp: Option<&Ty>) -> ir::Expr {
        let target = exp.map(|t| match t {
            Ty::Option(inner) | Ty::Result(inner, _) => (**inner).clone(),
            other => other.clone(),
        });
        let (elem_exp, kind) = match &target {
            Some(Ty::List(e)) => (Some((**e).clone()), 0),
            Some(Ty::Slice(e)) | Some(Ty::Array(e, _)) => (Some((**e).clone()), 1),
            _ => (None, 1),
        };
        let mut out = vec![];
        let mut elem_ty = elem_exp.clone();
        for it in items {
            let x = match &elem_ty {
                Some(t) => self.expr_as(it, &t.clone()),
                None => {
                    let x = self.expr(it, None);
                    elem_ty = Some(x.ty.clone());
                    x
                }
            };
            let x = self.consume(x);
            out.push(x);
        }
        let Some(elem) = elem_ty else {
            self.err(Diagnostic::new("E0107", "cannot tell the element type of an empty list", span, "add a type annotation, as in `const items: List<i64> = []`"));
            return ir::Expr::poison(span);
        };
        if kind == 0 {
            return self.mk(K::ListLit(out), Ty::List(Box::new(elem)), span);
        }
        if let Some(Ty::Array(_, n)) = &target {
            if *n as usize != items.len() {
                self.err(Diagnostic::new("E0101", format!("expected {} values, found {}", n, items.len()), span, "wrong number of values"));
            }
        }
        if items.is_empty() {
            if let Some(Ty::Slice(_)) = &target {
                // An empty slice: a view of an empty list, which allocates nothing.
                let list = self.mk(K::ListLit(vec![]), Ty::List(Box::new(elem.clone())), span);
                return self.mk(K::Coerce(Coerce::ListSlice, Box::new(list)), Ty::Slice(Box::new(elem)), span);
            }
            self.err(unsupported("empty arrays", span));
            return ir::Expr::poison(span);
        }
        let n = out.len() as u64;
        self.mk(K::Array(out), Ty::Array(Box::new(elem), n), span)
    }

    // ---------- calls ----------

    fn call(&mut self, callee: &ast::Expr, args: &[ast::Arg], span: Span, exp: Option<&Ty>) -> ir::Expr {
        if let ast::ExprKind::Field(base, name) = &callee.kind {
            // `module.function(...)` and `Type.function(...)` are resolved without `field`:
            // what may follow the dot is recorded here, for completion.
            if self.index.is_some() {
                self.index_static_dot(base, name);
            }
            if self.c_namespace(base).is_some() {
                return self.c_call(name, args, span);
            }
        }
        match &callee.kind {
            ast::ExprKind::Name(n) if self.resolve_local(&n.name).is_none() => {
                // `Rgb(1.0, 0.5, 0.0)` and `Text("Hi")`: a variant or constructor of the type
                // expected here.
                match self.implicit_target(n, exp) {
                    Ok(Some(t)) => return self.static_call(t, n.span, n, args, span, exp, None),
                    Ok(None) => {}
                    Err(()) => {
                        for a in args {
                            self.expr(&a.value, None);
                        }
                        return ir::Expr::poison(span);
                    }
                }
                if self.taken_names.contains(&n.name) {
                    self.args_of_unknown(args);
                    return ir::Expr::poison(span);
                }
                if matches!(n.name.as_str(), "spawn" | "print" | "eprint" | "panic" | "error" | "ref_count" | "same" | "size_of" | "alloc" | "free" | "Some" | "Ok" | "Err") && !self.globals.contains_key(&n.name) {
                    self.index_builtin(n.name.clone(), n.span);
                }
                match n.name.as_str() {
                    // `__same_props(a, b)`, which the methods written for a component use
                    // (components.rs): `a == b` where `==` tells whether a prop changed, and
                    // `false` where it cannot: a type without `==`, or one that holds a
                    // `shared` handle, whose object can change while the handle stays. Two
                    // functions are the same when they are one that uses no variable from
                    // around it, as a function's name and a closure over nothing are.
                    "__same_props" if !self.globals.contains_key(&n.name) => {
                        if args.len() != 2 {
                            self.arity_error("`__same_props`", 2, args.len(), span);
                            return ir::Expr::poison(span);
                        }
                        self.no_named(&args[0]);
                        self.no_named(&args[1]);
                        let a = self.expr(&args[0].value, None);
                        let b = self.expr_as(&args[1].value, &a.ty);
                        if a.ty.is_poison() || b.ty.is_poison() {
                            return ir::Expr::poison(span);
                        }
                        if self.comparable(&a.ty) && self.free_of_shared(&a.ty) {
                            return self.mk(K::Binary(BinOp::Eq, Box::new(a), Box::new(b)), Ty::Bool, span);
                        }
                        if matches!(a.ty, Ty::Fn(..)) {
                            return self.mk(K::Builtin(Builtin::Same, vec![ir::Arg { expr: a, mode: ParamMode::Read }, ir::Arg { expr: b, mode: ParamMode::Read }]), Ty::Bool, span);
                        }
                        return self.mk(K::Bool(false), Ty::Bool, span);
                    }
                    "spawn" => return self.spawn(args, span),
                    "print" | "eprint" => {
                        let b = if n.name == "print" { Builtin::Print } else { Builtin::Eprint };
                        if args.len() > 1 {
                            self.err(Diagnostic::new("E0102", format!("`{}` takes one value, found {}", n.name, args.len()), span, "use interpolation to show several values: \"{a} {b}\""));
                            return ir::Expr::poison(span);
                        }
                        let mut out = vec![];
                        for a in args {
                            self.no_named(a);
                            let v = self.expr(&a.value, None);
                            if v.ty == Ty::Void {
                                self.err(Diagnostic::new("E0101", "this expression has no value to print", a.value.span, "it returns `void`"));
                            }
                            out.push(ir::Arg { expr: v, mode: ParamMode::Read });
                        }
                        return self.mk(K::Builtin(b, out), Ty::Void, span);
                    }
                    "panic" => {
                        let v = self.single_arg(args, &n.name, span);
                        let Some(a) = v else { return ir::Expr::poison(span) };
                        let x = self.expr_as(&a.value, &Ty::Str);
                        return self.mk(K::Builtin(Builtin::Panic, vec![ir::Arg { expr: x, mode: ParamMode::Read }]), Ty::Never, span);
                    }
                    "error" => {
                        let Some(a) = self.single_arg(args, &n.name, span) else { return ir::Expr::poison(span) };
                        let x = self.expr_as(&a.value, &Ty::String);
                        let x = self.consume(x);
                        return self.mk(K::ErrorNew(Box::new(x)), Ty::Error, span);
                    }
                    "Some" => {
                        let Some(a) = self.single_arg(args, &n.name, span) else { return ir::Expr::poison(span) };
                        // Where a `Result<T?>` is expected, as in a `return`, the optional is its value.
                        let inner = match exp {
                            Some(Ty::Option(t)) => Some((**t).clone()),
                            Some(Ty::Result(v, _)) => match &**v {
                                Ty::Option(t) => Some((**t).clone()),
                                _ => None,
                            },
                            _ => None,
                        };
                        let x = match &inner {
                            Some(t) => self.expr_as(&a.value, t),
                            None => self.expr(&a.value, None),
                        };
                        let x = self.consume(x);
                        let t = Ty::Option(Box::new(x.ty.clone()));
                        return self.mk(K::Coerce(Coerce::Some, Box::new(x)), t, span);
                    }
                    "Ok" | "Err" => {
                        let Some(a) = self.single_arg(args, &n.name, span) else { return ir::Expr::poison(span) };
                        let Some(Ty::Result(v, e)) = exp else {
                            self.err(Diagnostic::new("E0107", format!("cannot tell which `Result` type `{}` makes", n.name), span, "use it where a `Result` is expected, such as a `return`"));
                            return ir::Expr::poison(span);
                        };
                        let (inner, co) = if n.name == "Ok" { ((**v).clone(), Coerce::Ok) } else { ((**e).clone(), Coerce::Err) };
                        let rt = Ty::Result(v.clone(), e.clone());
                        if n.name == "Err" && inner == Ty::Error && matches!(&a.value.kind, ast::ExprKind::Str(_)) {
                            let d = Diagnostic::new("E0101", "expected `Error`, found `str`", a.value.span, "an `Error` is needed here; `error(...)` makes a failed `Result` of a text");
                            self.err(d.suggestion(format!("change `Err` to `error` on line {}", self.line_of(n.span)), vec![edit(n.span, "error")]));
                            return ir::Expr::poison(span);
                        }
                        let x = self.expr_as(&a.value, &inner);
                        let x = self.consume(x);
                        return self.mk(K::Coerce(co, Box::new(x)), rt, span);
                    }
                    "ref_count" | "same" => {
                        let want = if n.name == "same" { 2 } else { 1 };
                        if args.len() != want {
                            self.arity_error(&format!("`{}`", n.name), want, args.len(), span);
                            return ir::Expr::poison(span);
                        }
                        let mut out = vec![];
                        for a in args {
                            self.no_named(a);
                            let v = self.expr(&a.value, None);
                            if !matches!(v.ty, Ty::Shared(..) | Ty::Poison) {
                                let shown = self.show(&v.ty);
                                self.err(Diagnostic::new("E0101", format!("`{}` needs a `shared` handle, found `{}`", n.name, shown), a.value.span, "not a handle"));
                                return ir::Expr::poison(span);
                            }
                            out.push(ir::Arg { expr: v, mode: ParamMode::Read });
                        }
                        if out.len() == 2 && out[0].expr.ty != out[1].expr.ty && !out[0].expr.ty.is_poison() && !out[1].expr.ty.is_poison() {
                            let a = self.show(&out[0].expr.ty);
                            let b = self.show(&out[1].expr.ty);
                            self.err(Diagnostic::new("E0104", format!("`same` needs two handles of one type, found `{}` and `{}`", a, b), span, "these can never be the same object"));
                            return ir::Expr::poison(span);
                        }
                        let (b, t) = if n.name == "same" { (Builtin::Same, Ty::Bool) } else { (Builtin::RefCount, I64) };
                        return self.mk(K::Builtin(b, out), t, span);
                    }
                    "size_of" | "alloc" if !matches!(self.globals.get(&n.name), Some(Sym::Fn(_))) => {
                        self.err(Diagnostic::new("E0115", format!("`{}` needs the type written out", n.name), n.span, if n.name == "alloc" { "as in `alloc<i64>(count)`" } else { "as in `size_of<i64>()`" }));
                        for a in args {
                            self.expr(&a.value, None);
                        }
                        return ir::Expr::poison(span);
                    }
                    "free" if !matches!(self.globals.get(&n.name), Some(Sym::Fn(_))) => {
                        self.need_unsafe("`free`", span);
                        let Some(a) = self.single_arg(args, "free", span) else { return ir::Expr::poison(span) };
                        let p = self.expr(&a.value, None);
                        if !matches!(p.ty, Ty::Ptr(_) | Ty::Poison) {
                            let shown = self.show(&p.ty);
                            self.err(Diagnostic::new("E0101", format!("`free` needs a pointer, found `{}`", shown), a.value.span, "it frees memory from `alloc`"));
                            return ir::Expr::poison(span);
                        }
                        return self.mk(K::Builtin(Builtin::Free, vec![ir::Arg { expr: p, mode: ParamMode::Read }]), Ty::Void, span);
                    }
                    _ => {}
                }
                match self.globals.get(&n.name).copied() {
                    Some(Sym::Fn(f)) => {
                        self.add_ref(Sym::Fn(f), n.span);
                        if self.fns[f].owner.is_some() {
                            return ir::Expr::poison(span);
                        }
                        let explicit = HashMap::new();
                        self.call_expr(f, args, span, None, explicit)
                    }
                    Some(Sym::Struct(id)) if self.is_component(id) => {
                        self.add_ref(Sym::Struct(id), n.span);
                        self.component_call(id, n.span, args, span, exp)
                    }
                    Some(Sym::Struct(_)) | Some(Sym::Enum(_)) => {
                        self.err(Diagnostic::new("E0101", format!("`{}` is a type and cannot be called", n.name), n.span, "write a struct literal: `Name { field: value }`"));
                        ir::Expr::poison(span)
                    }
                    Some(Sym::Const(_)) => {
                        self.err(Diagnostic::new("E0101", format!("`{}` is a constant and cannot be called", n.name), n.span, "not a function"));
                        ir::Expr::poison(span)
                    }
                    _ => {
                        if !self.no_member(n, exp) {
                            self.unknown_name(n);
                        }
                        for a in args {
                            self.expr(&a.value, None);
                        }
                        ir::Expr::poison(span)
                    }
                }
            }
            ast::ExprKind::Name(_) => self.call_value(callee, args, span),
            // `items.map<String>(f)`, `Holder<i64>.of<String>(x)`: type arguments written out.
            ast::ExprKind::Field(base, name) | ast::ExprKind::GenericField(base, name, _) => {
                let targs = match &callee.kind {
                    ast::ExprKind::GenericField(_, _, t) => Some((t.as_slice(), callee.span)),
                    _ => None,
                };
                if let Some(m) = self.module_of(base) {
                    if let Some((_, tspan)) = targs {
                        self.err(Diagnostic::new("E0103", format!("`{}.{}` does not take type arguments", m, name.name), tspan, "it has no type parameters"));
                        return ir::Expr::poison(span);
                    }
                    return self.module_call(&m, name, args, span);
                }
                if let Some(m) = self.imported_module(base) {
                    if !name.name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
                        return self.module_fn_call(m, name, args, span, HashMap::new(), targs);
                    }
                    // `lib.SearchBox(...)`: a component of another module, placed in a view.
                    if targs.is_none() {
                        if let Some((Sym::Struct(id), true, _)) = self.own_items[m].get(&name.name).copied() {
                            if self.is_component(id) {
                                self.add_ref(Sym::Struct(id), name.span);
                                return self.component_call(id, callee.span, args, span, exp);
                            }
                        }
                    }
                }
                if let ast::ExprKind::TypePath { name: tname, args: type_args } = &base.kind {
                    let t = ast::TypeExpr::Named { name: tname.clone(), args: type_args.clone(), span: base.span };
                    let ty = self.resolve_type(&t);
                    return self.static_call(ty, base.span, name, args, span, exp, targs);
                }
                if let Some(ty) = self.type_of_name(base) {
                    if let ast::ExprKind::Name(tn) = &base.kind {
                        match &ty {
                            Ty::Struct(id) => self.add_ref(Sym::Struct(*id), tn.span),
                            Ty::Enum(id) => self.add_ref(Sym::Enum(*id), tn.span),
                            _ if !self.globals.contains_key(&tn.name) => self.index_builtin(format!("type {}", tn.name), tn.span),
                            _ => {}
                        }
                    }
                    return self.static_call(ty, base.span, name, args, span, exp, targs);
                }
                self.method_call(base, name, args, span, exp, targs)
            }
            ast::ExprKind::TypePath { name, args: targs } if name.name == "__objc" => self.objc_intrinsic(targs, args, span),
            ast::ExprKind::TypePath { name, args: targs } if matches!(name.name.as_str(), "alloc" | "size_of") && !matches!(self.globals.get(&name.name), Some(Sym::Fn(_))) => {
                if targs.len() != 1 {
                    self.err(Diagnostic::new("E0115", format!("`{}` takes 1 type argument, found {}", name.name, targs.len()), callee.span, "wrong number of type arguments"));
                    return ir::Expr::poison(span);
                }
                let t = self.pointee_type(&targs[0]);
                let null = self.mk(K::Null, Ty::Ptr(Box::new(t.clone())), name.span);
                if name.name == "size_of" {
                    if !args.is_empty() {
                        self.arity_error("`size_of`", 0, args.len(), span);
                    }
                    return self.mk(K::Builtin(Builtin::SizeOf, vec![ir::Arg { expr: null, mode: ParamMode::Read }]), I64, span);
                }
                self.need_unsafe("`alloc`", span);
                let Some(a) = self.single_arg(args, "alloc", span) else { return ir::Expr::poison(span) };
                let n = self.expr_as(&a.value, &I64);
                self.mk(K::Builtin(Builtin::Alloc, vec![ir::Arg { expr: n, mode: ParamMode::Read }]), Ty::Ptr(Box::new(t)), span)
            }
            ast::ExprKind::TypePath { name, args: targs } => {
                // `largest<i64>(items)`: type arguments written out.
                let Some(Sym::Fn(f)) = self.globals.get(&name.name).copied() else {
                    self.err(Diagnostic::new("E0101", format!("`{}` is not a generic function", name.name), name.span, "only functions take type arguments in a call"));
                    return ir::Expr::poison(span);
                };
                self.add_ref(Sym::Fn(f), name.span);
                let params = self.fns[f].tparams.clone();
                if params.len() != targs.len() {
                    self.err(Diagnostic::new(
                        "E0115",
                        format!("`{}` takes {} type argument{}, found {}", name.name, params.len(), if params.len() == 1 { "" } else { "s" }, targs.len()),
                        callee.span,
                        "wrong number of type arguments",
                    ));
                    return ir::Expr::poison(span);
                }
                let mut subst = HashMap::new();
                for (p, t) in params.iter().zip(targs) {
                    let ty = self.resolve_type(t);
                    subst.insert(*p, ty);
                }
                self.call_expr(f, args, span, None, subst)
            }
            _ => self.call_value(callee, args, span),
        }
    }

    /// A call through a `fn` value: `f(x)` where `f` is a variable, or any expression of `fn` type.
    /// Its arguments follow the modes of its type as a named function's follow its parameters'
    /// (SPEC.md section 8.1): `mut` written at the call and the place changed, `own` moved.
    fn call_value(&mut self, callee: &ast::Expr, args: &[ast::Arg], span: Span) -> ir::Expr {
        let f = self.expr(callee, None);
        // A function behind a `shared` handle or a `Box` is called directly.
        let f = if matches!(&f.ty, Ty::Shared(t, _) | Ty::Boxed(t) if matches!(**t, Ty::Fn(..))) { self.auto_deref(f) } else { f };
        let (params, ret, modes) = match &f.ty {
            Ty::Fn(ps, r, m) => (ps.clone(), (**r).clone(), *m),
            Ty::CFn(ps, r) => {
                // C code, through a pointer nothing checks: it may be null, or wrong.
                self.need_unsafe("calling a C function pointer", span);
                (ps.clone(), (**r).clone(), Modes::READ)
            }
            Ty::Poison => {
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
            other => {
                let shown = self.show(other);
                self.err(Diagnostic::new("E0101", format!("`{}` is not a function, so it cannot be called", shown), callee.span, format!("this is {} `{}`", article(&shown), shown)));
                return ir::Expr::poison(span);
            }
        };
        if args.len() != params.len() {
            self.arity_error("this function value", params.len(), args.len(), span);
            return ir::Expr::poison(span);
        }
        let callee_text = self.text(callee.span).to_string();
        let fname = if callee_text.len() <= 32 && !callee_text.contains('\n') { format!("`{}`", callee_text) } else { "this function value".to_string() };
        let mut out = vec![];
        for (i, (a, pt)) in args.iter().zip(&params).enumerate() {
            if let Some(n) = &a.name {
                self.err(Diagnostic::new("E0103", "this function's arguments cannot be named", n.span, "remove the name"));
            }
            let mode = modes.get(i);
            if mode == ParamMode::Mut {
                let v = self.expr(&a.value, Some(pt));
                if v.ty.is_poison() || pt.is_poison() {
                    out.push(ir::Arg { expr: v, mode });
                    continue;
                }
                if a.mut_span.is_none() {
                    let text = self.text(a.value.span);
                    let line = self.line_of(a.value.span);
                    self.err(
                        Diagnostic::new("E0202", format!("{} modifies its argument, so the call must say `mut`", fname), a.value.span, "passed without `mut`")
                            .related(callee.span, format!("its type, `{}`, takes it as `mut`", self.show(&f.ty)))
                            .fix(format!("change `{}` to `mut {}` on line {}", text, text, line), vec![edit(a.value.span, format!("mut {}", text))]),
                    );
                }
                if v.ty != *pt {
                    let want = self.show(pt);
                    let found = self.show(&v.ty);
                    self.err(Diagnostic::new("E0101", format!("expected `{}`, found `{}`", want, found), a.value.span, format!("a `mut` argument must be exactly {} `{}`", article(&want), want)));
                    out.push(ir::Arg { expr: ir::Expr::poison(a.value.span), mode });
                    continue;
                }
                if !is_place(&v) {
                    self.err(Diagnostic::new("E0205", "only a variable or one of its fields can be passed as `mut`", a.value.span, "this is a temporary value"));
                    out.push(ir::Arg { expr: ir::Expr::poison(a.value.span), mode });
                    continue;
                }
                if a.mut_span.is_some() {
                    self.check_mutable(&v, a.value.span, Some(&format!("{} modifies it here", fname)));
                }
                out.push(ir::Arg { expr: v, mode });
                continue;
            }
            if let Some(m) = a.mut_span {
                let what = if mode == ParamMode::Own { "takes this argument" } else { "does not modify this argument" };
                self.err(
                    Diagnostic::new("E0203", format!("{} {}, so the call must not say `mut`", fname, what), m, "remove `mut`")
                        .fix("remove `mut`", vec![edit(Span { lo: m.lo, hi: a.value.span.lo }, "")]),
                );
            }
            if mode == ParamMode::Read && matches!(a.value.kind, ast::ExprKind::Closure { .. }) && matches!(pt, Ty::Fn(..)) {
                self.borrow_closure = true;
            }
            let v = self.expr(&a.value, Some(pt));
            self.borrow_closure = false;
            let v = if mode == ParamMode::Read { self.element_views(v, pt) } else { v };
            let v = self.coerce(v, pt);
            let v = if mode == ParamMode::Own { self.consume(v) } else { v };
            out.push(ir::Arg { expr: v, mode });
        }
        self.mut_overlap(&mut out, span);
        let out = out.into_iter().map(|a| a.expr).collect();
        self.mk(K::CallValue(Box::new(f), out), ret, span)
    }

    /// A closure literal: checked as its own function, which captures the variables it uses.
    /// `async (a) => body`. The body becomes a hidden async function that takes the closure's
    /// parameters and then what it captures; the closure itself is `(a) => hidden(a, captures)`.
    /// So each call starts a task with its own copies, which may outlive the closure.
    fn async_closure(&mut self, params: &[ast::ClosureParam], body: &ast::ClosureBody, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let borrowed = std::mem::take(&mut self.borrow_closure);
        self.spawn_closure = false;
        // A task keeps its arguments until it finishes, after the call that started it.
        let exp_modes = match exp {
            Some(Ty::Fn(_, _, m)) => *m,
            _ => Modes::READ,
        };
        for (i, p) in params.iter().enumerate() {
            let m = if p.mode != ParamMode::Read { p.mode } else { exp_modes.get(i) };
            if m != ParamMode::Read {
                let word = if m == ParamMode::Mut { "mut" } else { "own" };
                self.err(Diagnostic::new("E0705", format!("an async closure cannot take `{} {}`", word, p.name.name), p.mode_span.unwrap_or(p.name.span), "each task it starts keeps a copy of its arguments until it finishes"));
                return ir::Expr::poison(span);
            }
        }
        let (exp_params, exp_ret) = match exp {
            Some(Ty::Fn(ps, r, _)) if ps.len() == params.len() => match &**r {
                Ty::Task(inner) => (Some(ps.clone()), Some((**inner).clone())),
                r if r.is_poison() => (Some(ps.clone()), None),
                r => {
                    let shown = self.show(r);
                    self.err(Diagnostic::new("E0101", format!("an async closure gives a task, but a function returning `{}` is expected", shown), span, "remove `async`, or expect a `Task<...>`"));
                    return ir::Expr::poison(span);
                }
            },
            Some(Ty::Fn(ps, _, _)) => {
                let n = ps.len();
                self.err(Diagnostic::new(
                    "E0136",
                    format!("this closure takes {} parameter{}, but {} {} expected", params.len(), if params.len() == 1 { "" } else { "s" }, n, if n == 1 { "is" } else { "are" }),
                    span,
                    format!("expected {} parameter{}", n, if n == 1 { "" } else { "s" }),
                ));
                return ir::Expr::poison(span);
            }
            _ => (None, None),
        };
        let (start_ret, exp_ret) = closure_ret_start(exp_ret);
        // Inside a generic function the hidden function is generic too, over the same type
        // parameters, and each copy of the closure calls the matching copy of it.
        let tparams = self.cur.tparams.clone();
        let mut ptys = vec![];
        for (i, p) in params.iter().enumerate() {
            let name = &p.name;
            let ty = match (&p.ty, &exp_params) {
                (Some(t), _) => self.resolve_type(t),
                (None, Some(ps)) => ps[i].clone(),
                (None, None) => {
                    self.err(Diagnostic::new(
                        "E0107",
                        format!("cannot tell the type of closure parameter `{}`", name.name),
                        name.span,
                        format!("write it out, as in `async ({}: i64) => ...`", name.name),
                    ));
                    Ty::Poison
                }
            };
            ptys.push(ty);
        }
        self.closure_count += 1;
        let fid = self.fns.len();
        self.closure_home.1 += 1;
        let c_name = format!("uni_closure_{}_{}_task", self.closure_home.0, self.closure_home.1);
        let hidden = format!("async closure {}", self.closure_count);
        let mut infos = vec![];
        for (p, ty) in params.iter().zip(&ptys) {
            let name = &p.name;
            let copied = self.closure_task_copy(ty);
            if copied.is_none() && !is_plain_copy(ty, self) && !ty.is_poison() {
                let shown = self.show(ty);
                self.err(Diagnostic::new(
                    "E0705",
                    format!("an async closure cannot take `{}: {}`", name.name, shown),
                    name.span,
                    "the task keeps a copy of its arguments until it finishes, and this cannot be copied",
                ));
            }
            infos.push(ParamInfo { name: name.name.clone(), mode: ParamMode::Read, ty: ty.clone(), span: name.span, name_span: name.span, default: None, is_self: false, copied });
        }
        self.fns.push(FnInfo {
            name: "closure".into(),
            span,
            params: infos,
            ret: Ty::Poison,
            ret_span: None,
            owner: None,
            decl: None,
            body: None,
            c_name: c_name.clone(),
            test_name: None,
            tparams: tparams.clone(),
            ret_ref: false,
            is_async: true,
            blocking: false,
            is_unsafe: false,
            is_extern: false,
            export: None,
            public: false,
        });
        self.out.push(None);
        let ctx = Ctx {
            ret: start_ret,
            fn_name: "closure".into(),
            closure_owned: true,
            scope: span,
            infer_ret: exp_ret.is_none(),
            is_async: true,
            blocking: Blocking::Async,
            tparams: tparams.clone(),
            unsafe_ok: self.cur.unsafe_ok,
            ..Ctx::global()
        };
        let saved = std::mem::replace(&mut self.cur, ctx);
        self.outer.push(saved);
        let saved_ref = std::mem::replace(&mut self.cur_ret_ref, false);
        let mut pids = vec![];
        for (i, name) in params.iter().map(|p| &p.name).enumerate() {
            let (ty, mode) = match &self.fns[fid].params[i].copied {
                Some(t) => (t.clone(), ParamMode::Own),
                None => (ptys[i].clone(), ParamMode::Read),
            };
            let id = self.new_local(&name.name, ty, LocalKind::Param(mode), mode == ParamMode::Own, name.span, None);
            self.cur.locals[id].sources = if mode == ParamMode::Own { vec![ViewSource::Owner(id)] } else { vec![ViewSource::Param] };
            pids.push(id);
        }
        let mut block = match body {
            ast::ClosureBody::Expr(e) => {
                let v = match &exp_ret {
                    Some(r) => self.expr_as(e, r),
                    None => self.expr(e, None),
                };
                let v = if self.cur.infer_ret && self.cur.ret.is_poison() { self.settle_ret(v, e.span) } else { v };
                let ret_now = self.cur.ret.clone();
                let v = if ret_now == Ty::Void || ret_now.is_poison() { v } else { self.consume(v) };
                if ret_now == Ty::Void || v.ty == Ty::Never {
                    ir::Block { stmts: vec![ir::Stmt::Expr(v)] }
                } else {
                    self.check_returned_view(&v);
                    ir::Block { stmts: vec![ir::Stmt::Return(Some(v))] }
                }
            }
            ast::ClosureBody::Block(b) => {
                let blk = self.block(b);
                if self.cur.infer_ret && self.cur.ret.is_poison() {
                    self.settle_ret_void(span);
                }
                let ret_now = self.cur.ret.clone();
                let nothing = ret_now == Ty::Void || matches!(&ret_now, Ty::Result(v, _) if **v == Ty::Void);
                if !nothing && !ret_now.is_poison() && !always_returns(&blk) {
                    let shown = self.show(&ret_now);
                    self.err(Diagnostic::new("E0402", "this closure does not return a value on every path", span, format!("it must return {} `{}`", article(&shown), shown)));
                }
                blk
            }
        };
        if self.cur.infer_ret {
            self.settle_errors(&mut block);
        }
        self.cur_ret_ref = saved_ref;
        last_use_moves(&mut block, &self.cur.local_refs, &self.cur.deferred);
        self.lift_awaits(&mut block);
        let ctx = std::mem::replace(&mut self.cur, self.outer.pop().unwrap());
        self.index_ctx(&ctx);
        let ret = ctx.ret.clone();
        let mut locals = ctx.locals;
        // What the body uses of the enclosing function becomes further parameters.
        let mut cap_names = vec![];
        let mut refused = false;
        for &(parent, own, _) in &ctx.captures {
            let pty = self.cur.locals[parent].ty.clone();
            let name = self.cur.locals[parent].name.clone();
            let decl = self.cur.locals[parent].decl;
            let at = ctx.local_refs.get(own).and_then(|r| r.first().copied()).unwrap_or(span);
            let copied = self.closure_task_copy(&pty);
            if is_view_type(&pty) {
                refused = true;
                self.err(
                    Diagnostic::new("E0307", format!("this closure keeps `{}`, which is a view, so it cannot outlive it", name), at, "each task an async closure starts owns what it uses")
                        .related(decl, format!("`{}` refers to data owned elsewhere; use a `.copy()` of it instead", name)),
                );
            } else if copied.is_none() && !is_plain_copy(&pty, self) && !pty.is_poison() {
                refused = true;
                let d = self.no_copy_error(&pty, at, format!("each task an async closure starts gets its own copy of `{}`", name));
                self.err(d.related(decl, "declared here; put it behind `shared` to use it from the tasks"));
            }
            locals[own].kind = LocalKind::Param(if copied.is_some() { ParamMode::Own } else { ParamMode::Read });
            pids.push(own);
            self.fns[fid].params.push(ParamInfo { name: name.clone(), mode: ParamMode::Read, ty: pty, span: decl, name_span: decl, default: None, is_self: false, copied });
            cap_names.push(ast::Ident { name, span: at });
        }
        for &p in &pids {
            let l = &mut locals[p];
            l.by_ref = l.kind == LocalKind::Param(ParamMode::Read) && !crate::codegen::pass_by_value(&l.ty, &self.structs_sizes(&l.ty));
        }
        self.fns[fid].ret = ret.clone();
        self.out[fid] = Some(ir::Function {
            span: self.fns[fid].span,
            name: "closure".into(),
            c_name,
            params: pids,
            ret: ret.clone(),
            locals,
            body: block,
            reorder: false,
            noinline: false,
            inline: false,
            is_test: None,
            tparams: tparams.clone(),
            ret_ref: false,
            closure: None,
            is_async: true,
            is_extern: false,
            export: None,
        });
        if refused {
            return ir::Expr::poison(span);
        }
        // The closure: `(a) => hidden(a, captures)`.
        let name_of = |n: &ast::Ident| ast::Arg { name: None, mut_span: None, value: ast::Expr { kind: ast::ExprKind::Name(n.clone()), span: n.span } };
        let mut args: Vec<ast::Arg> = params.iter().map(|p| name_of(&p.name)).collect();
        args.extend(cap_names.iter().map(name_of));
        let hidden_name = ast::Ident { name: hidden.clone(), span };
        let callee = if tparams.is_empty() {
            ast::Expr { kind: ast::ExprKind::Name(hidden_name), span }
        } else {
            // `hidden<T, U>(...)`, with the closure's own type parameters.
            let args = tparams.iter().map(|&p| ast::TypeExpr::Named { name: ast::Ident { name: self.tparams[p as usize].name.clone(), span }, args: vec![], span }).collect();
            ast::Expr { kind: ast::ExprKind::TypePath { name: hidden_name, args }, span }
        };
        let call = ast::ClosureBody::Expr(ast::Expr { kind: ast::ExprKind::Call { callee: Box::new(callee), args }, span });
        let fty = Ty::Fn(ptys, Box::new(Ty::Task(Box::new(ret))), Modes::READ);
        self.globals.insert(hidden.clone(), Sym::Fn(fid));
        self.borrow_closure = borrowed;
        let value = self.closure(params, &call, false, span, Some(&fty));
        self.globals.remove(&hidden);
        value
    }

    fn closure(&mut self, params: &[ast::ClosureParam], body: &ast::ClosureBody, trailing: bool, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let borrowed = std::mem::take(&mut self.borrow_closure) || trailing;
        let for_spawn = std::mem::take(&mut self.spawn_closure);
        let blocking = if for_spawn { Blocking::Allowed } else { self.cur.blocking };
        let on_worker = for_spawn || self.cur.on_worker;
        // Where an optional function is expected (`on_submit: fn(mut S)? = None`), the closure
        // is the function inside it, and becomes `Some` where it is given.
        let exp = match exp {
            Some(Ty::Option(inner)) if matches!(**inner, Ty::Fn(..)) => Some(&**inner),
            e => e,
        };
        let (exp_params, exp_ret, exp_modes) = match exp {
            Some(Ty::Fn(ps, r, m)) if ps.len() == params.len() => (Some(ps.clone()), Some((**r).clone()), Some(*m)),
            Some(Ty::Fn(ps, _, _)) => {
                let n = ps.len();
                self.err(Diagnostic::new(
                    "E0136",
                    format!("this closure takes {} parameter{}, but {} {} expected", params.len(), if params.len() == 1 { "" } else { "s" }, n, if n == 1 { "is" } else { "are" }),
                    span,
                    format!("expected {} parameter{}", n, if n == 1 { "" } else { "s" }),
                ));
                return ir::Expr::poison(span);
            }
            _ => (None, None, None),
        };
        // With nothing expected of its result, a body's value is dropped, as an expression
        // statement's is: `(mut app) => app.items.remove(i)` is a `fn(mut App)`.
        let drop_value = exp_ret == Some(Ty::Void) && matches!(body, ast::ClosureBody::Expr(_));
        let (start_ret, exp_ret) = closure_ret_start(exp_ret);
        let mut ptys = vec![];
        for (i, p) in params.iter().enumerate() {
            let ty = match (&p.ty, &exp_params) {
                (Some(t), _) => self.resolve_type(t),
                (None, Some(ps)) => ps[i].clone(),
                (None, None) => {
                    self.err(Diagnostic::new(
                        "E0107",
                        format!("cannot tell the type of closure parameter `{}`", p.name.name),
                        p.name.span,
                        format!("write it out, as in `({}{}: i64) => ...`", mode_prefix(p.mode), p.name.name),
                    ));
                    Ty::Poison
                }
            };
            ptys.push(ty);
        }
        // The modes of the closure's type, and how its body may use each parameter: as
        // written, except that `own` may be left out, as at call sites, and a parameter
        // written without `mut` where `mut` is expected is read-only, which the closure may
        // be, as it changes nothing.
        let (modes, local_modes) = self.closure_modes(params, &ptys, exp_modes, exp);
        self.closure_count += 1;
        let fid = self.fns.len();
        self.closure_home.1 += 1;
        let c_name = format!("uni_closure_{}_{}", self.closure_home.0, self.closure_home.1);
        let tparams = self.cur.tparams.clone();
        self.fns.push(FnInfo {
            name: "closure".into(),
            span,
            params: vec![],
            ret: Ty::Void,
            ret_span: None,
            owner: None,
            decl: None,
            body: None,
            c_name: c_name.clone(),
            test_name: None,
            tparams: tparams.clone(),
            ret_ref: false,
            is_async: false,
            blocking: false,
            is_unsafe: false,
            is_extern: false,
            export: None,
            public: false,
        });
        self.out.push(None);
        let infer = exp_ret.is_none();
        let ctx = Ctx {
            ret: start_ret,
            fn_name: "closure".into(),
            closure_owned: !borrowed,
            scope: span,
            no_return: if trailing { Some("a trailing block") } else { None },
            infer_ret: infer,
            tparams: tparams.clone(),
            blocking,
            on_worker,
            unsafe_ok: self.cur.unsafe_ok,
            ..Ctx::global()
        };
        let saved = std::mem::replace(&mut self.cur, ctx);
        self.outer.push(saved);
        let saved_ref = std::mem::replace(&mut self.cur_ret_ref, false);
        let mut pids = vec![];
        for (i, (p, ty)) in params.iter().zip(&ptys).enumerate() {
            let mode = local_modes[i];
            let id = self.new_local(&p.name.name, ty.clone(), LocalKind::Param(mode), mode != ParamMode::Read, p.name.span, None);
            self.cur.locals[id].sources = if mode == ParamMode::Own { vec![ViewSource::Owner(id)] } else { vec![ViewSource::Param] };
            // A `mut` parameter, and a read-only one where the type says `mut`, is a pointer.
            self.cur.locals[id].by_ref = modes.get(i) == ParamMode::Mut;
            if mode == ParamMode::Read && modes.get(i) == ParamMode::Mut {
                self.cur.mut_hints.push(id);
            }
            pids.push(id);
        }
        let block = match body {
            ast::ClosureBody::Expr(e) if drop_value => {
                let stmt = ast::Stmt::Expr(e.clone());
                let mut out = vec![];
                self.stmt(&stmt, &mut out);
                ir::Block { stmts: out }
            }
            ast::ClosureBody::Expr(e) => {
                let v = match &exp_ret {
                    Some(r) => self.expr_as(e, r),
                    None => self.expr(e, None),
                };
                let v = if infer { self.settle_ret(v, e.span) } else { v };
                let ret_now = self.cur.ret.clone();
                let v = if ret_now == Ty::Void || ret_now.is_poison() { v } else { self.consume(v) };
                if ret_now == Ty::Void || v.ty == Ty::Never {
                    ir::Block { stmts: vec![ir::Stmt::Expr(v)] }
                } else {
                    self.check_returned_view(&v);
                    ir::Block { stmts: vec![ir::Stmt::Return(Some(v))] }
                }
            }
            ast::ClosureBody::Block(b) => {
                let blk = self.block(b);
                if self.cur.infer_ret && self.cur.ret.is_poison() {
                    self.settle_ret_void(span);
                }
                let ret_now = self.cur.ret.clone();
                // As in a function, a body that ends without a value gives `Ok` for `Result<void>`.
                let nothing = ret_now == Ty::Void || matches!(&ret_now, Ty::Result(v, _) if **v == Ty::Void);
                if !nothing && !ret_now.is_poison() && !always_returns(&blk) {
                    let shown = self.show(&ret_now);
                    self.err(Diagnostic::new("E0402", "this closure does not return a value on every path", span, format!("it must return {} `{}`", article(&shown), shown)));
                }
                blk
            }
        };
        let mut block = block;
        if self.cur.infer_ret {
            self.settle_errors(&mut block);
        }
        self.cur_ret_ref = saved_ref;
        last_use_moves(&mut block, &self.cur.local_refs, &self.cur.deferred);
        let ctx = std::mem::replace(&mut self.cur, self.outer.pop().unwrap());
        self.index_ctx(&ctx);
        let ret = ctx.ret.clone();
        // What the closure captures, as values of the enclosing function.
        let mut inits = vec![];
        let mut caps = vec![];
        // Copies of fields first, read before any capture moves the variable they are in.
        let mut order: Vec<(usize, usize, bool)> = ctx.captures.clone();
        order.sort_by_key(|&(_, own, _)| !ctx.path_caps.iter().any(|x| x.0 == own));
        for &(parent, own, by_ref) in &order {
            let pty = self.cur.locals[parent].ty.clone();
            // Point at the first use inside the closure.
            let at = ctx.local_refs.get(own).and_then(|r| r.first().copied()).unwrap_or(span);
            let place = self.mk(K::Local(parent), pty.clone(), at);
            self.cur.local_refs[parent].push(span);
            if let Some((_, _, steps)) = ctx.path_caps.iter().find(|x| x.0 == own) {
                // `item.id`: a copy of the field, made now.
                let mut e = place;
                for &(sid, fi) in steps {
                    let ft = self.structs[sid].fields[fi].ty.clone();
                    e = self.mk(K::Field(Box::new(e), fi), ft, at);
                }
                inits.push(e);
                caps.push((own, false));
                continue;
            }
            if by_ref {
                inits.push(place);
            } else {
                // A name bound to part of another value (`const first = lists[0]`, `mut first = ...`) is a view too.
                let view_local = self.cur.locals[parent].kind == LocalKind::View && self.is_owned(&pty);
                if is_view_type(&pty) || view_local {
                    let name = self.cur.locals[parent].name.clone();
                    let decl = self.cur.locals[parent].decl;
                    // A struct's plain fields would have been copied: say so.
                    let note = if matches!(pty, Ty::Struct(_)) {
                        format!("`{}` refers to data owned elsewhere; capture a `.copy()` of what the closure needs instead (it copies the plain fields it reads, such as numbers, by itself)", name)
                    } else {
                        format!("`{}` refers to data owned elsewhere; capture a `.copy()` instead", name)
                    };
                    self.err(Diagnostic::new("E0307", format!("this closure keeps `{}`, which is a view, so it cannot outlive it", name), span, "a returned or stored closure owns what it captures").related(decl, note));
                    inits.push(place);
                } else {
                    inits.push(self.consume(place));
                }
            }
            caps.push((own, by_ref));
        }
        self.out[fid] = Some(ir::Function {
            span: self.fns[fid].span,
            name: "closure".into(),
            c_name,
            params: pids,
            ret: ret.clone(),
            locals: ctx.locals,
            body: block,
            reorder: false,
            noinline: false,
            inline: false,
            is_test: None,
            tparams: tparams.clone(),
            ret_ref: false,
            closure: Some(caps),
            is_async: false,
            is_extern: false,
            export: None,
        });
        let targs = tparams.iter().map(|p| Ty::Param(*p)).collect();
        let ty = Ty::Fn(ptys, Box::new(ret), modes);
        self.mk(K::Closure(Box::new(ir::ClosureLit { fid, targs, captures: inits, owned: !borrowed })), ty, span)
    }

    /// The modes of a closure's `fn` type, and the mode each parameter has in its body. With
    /// no `fn` type expected, they are as written. Where one is expected, a parameter written
    /// `mut` or `own` must have that mode in it (E0215); one written without a mode is `own`
    /// where `own` is expected, as an argument needs no marker to be moved, and read-only where
    /// `mut` is, since a function that changes nothing may be given a value to change.
    fn closure_modes(&mut self, params: &[ast::ClosureParam], ptys: &[Ty], exp_modes: Option<Modes>, exp: Option<&Ty>) -> (Modes, Vec<ParamMode>) {
        if params.len() > Modes::MAX && params.iter().any(|p| p.mode != ParamMode::Read) {
            let at = params[Modes::MAX].name.span;
            self.err(Diagnostic::new("E0001", format!("a closure with `mut` or `own` parameters takes at most {} of them", Modes::MAX), at, "too many parameters"));
        }
        let Some(want) = exp_modes else {
            let local: Vec<ParamMode> = params.iter().map(|p| p.mode).collect();
            return (Modes::of(local.iter().copied()), local);
        };
        let mut local = vec![];
        for (i, p) in params.iter().enumerate() {
            let w = want.get(i);
            local.push(match (p.mode, w) {
                (ParamMode::Read, ParamMode::Own) => ParamMode::Own,
                (m, w) if m == w => m,
                (ParamMode::Read, _) => ParamMode::Read,
                (m, w) => {
                    if !ptys.get(i).is_some_and(|t| t.is_poison()) {
                        let shown = exp.map(|t| self.show(t)).unwrap_or_default();
                        let given = match w {
                            ParamMode::Read => "takes it read-only",
                            ParamMode::Mut => "lends it to be changed in place, with `mut`",
                            ParamMode::Own => "gives it to the closure to own",
                        };
                        let written = if m == ParamMode::Mut { "mut" } else { "own" };
                        let ms = p.mode_span.unwrap_or(p.name.span);
                        let (desc, text) = match w {
                            ParamMode::Mut => (format!("change `{}` to `mut`", written), "mut".to_string()),
                            _ => (format!("remove `{}`", written), String::new()),
                        };
                        let edit_span = if text.is_empty() { Span { lo: ms.lo, hi: p.name.span.lo } } else { ms };
                        self.err(
                            Diagnostic::new("E0215", format!("this closure takes `{} {}`, but the `{}` expected here {}", written, p.name.name, shown, given), ms, format!("declared `{}` here", written))
                                .suggestion(desc, vec![edit(edit_span, text)]),
                        );
                    }
                    m
                }
            });
        }
        let modes = Modes::of((0..params.len()).map(|i| want.get(i)));
        (modes, local)
    }

    fn no_named(&mut self, a: &ast::Arg) {
        if let Some(n) = &a.name {
            self.err(Diagnostic::new("E0103", "this function's arguments cannot be named", n.span, "remove the name"));
        }
        if let Some(m) = a.mut_span {
            self.err(Diagnostic::new("E0203", "this argument is not modified, so it must not say `mut`", m, "remove `mut`").fix(
                "remove `mut`",
                vec![edit(Span { lo: m.lo, hi: a.value.span.lo }, "")],
            ));
        }
    }

    fn single_arg<'b>(&mut self, args: &'b [ast::Arg], name: &str, span: Span) -> Option<&'b ast::Arg> {
        if args.len() != 1 {
            self.err(Diagnostic::new("E0102", format!("`{}` takes one value, found {}", name, args.len()), span, "expected exactly one value"));
            for a in args {
                self.expr(&a.value, None);
            }
            return None;
        }
        self.no_named(&args[0]);
        Some(&args[0])
    }

    fn arity_error(&mut self, what: &str, want: usize, got: usize, span: Span) {
        self.err(Diagnostic::new(
            "E0102",
            format!("{} takes {} argument{}, found {}", what, want, if want == 1 { "" } else { "s" }, got),
            span,
            format!("expected {} argument{}", want, if want == 1 { "" } else { "s" }),
        ));
    }

    /// Whether method `m` of a value of type `t` has type parameters of its own, which a call
    /// may write out: `items.iter().map<String>(f)`, `db.transaction<i64>(body)`.
    fn takes_type_args(&self, t: &Ty, m: &str) -> bool {
        let t = match t {
            Ty::Shared(i, _) | Ty::Boxed(i) | Ty::Ptr(i) => &**i,
            t => t,
        };
        let user = match t {
            Ty::Struct(sid) => self.structs[*sid].methods.get(m).copied(),
            Ty::Enum(eid) => self.enums[*eid].methods.get(m).copied(),
            _ => None,
        };
        match user {
            Some(f) => !self.own_tparams(f).is_empty(),
            None => matches!(t, Ty::Iter(_)) && m == "map" || *t == Ty::Arena && m == "alloc",
        }
    }

    /// A method's own type parameters, which come after those of its type.
    fn own_tparams(&self, f: usize) -> Vec<u32> {
        let owner = match &self.fns[f].owner {
            Some(Ty::Struct(sid)) => self.structs[self.structs[*sid].template.as_ref().map(|t| t.0).unwrap_or(*sid)].tparams.len(),
            Some(Ty::Enum(eid)) => self.enums[self.enums[*eid].template.as_ref().map(|t| t.0).unwrap_or(*eid)].tparams.len(),
            _ => 0,
        };
        let all = &self.fns[f].tparams;
        all[owner.min(all.len())..].to_vec()
    }

    /// A call to user function `f`. `subst` holds type arguments already known (from a struct
    /// instance or written out); the rest are inferred from the arguments.
    fn call_expr(&mut self, f: usize, args: &[ast::Arg], span: Span, receiver: Option<ir::Arg>, mut subst: HashMap<u32, Ty>) -> ir::Expr {
        let recv_text = receiver.as_ref().map(|r| self.text(r.expr.span).to_string());
        let (a, order) = self.call_args(f, args, span, receiver, &mut subst);
        let fname = self.fns[f].name.clone();
        let mut targs = vec![];
        let all = self.fns[f].tparams.clone();
        for &p in &all {
            match subst.get(&p) {
                Some(t) => targs.push(t.clone()),
                // An argument that already failed is why; it was reported.
                None if a.iter().any(|x| x.expr.ty.is_poison()) => return ir::Expr::poison(span),
                None => {
                    let pname = self.tparams[p as usize].name.clone();
                    let own = if recv_text.is_some() { self.own_tparams(f).len() } else { all.len() };
                    let example = vec!["i64"; own.max(1)].join(", ");
                    let call = match &recv_text {
                        Some(r) if r.len() <= 24 && !r.contains('\n') => format!("{}.{}<{}>(...)", r, fname, example),
                        Some(_) => format!(".{}<{}>(...)", fname, example),
                        None => format!("{}<{}>(...)", fname, example),
                    };
                    self.err(Diagnostic::new("E0107", format!("cannot tell the type `{}` of `{}`", pname, fname), span, format!("write it out, as in `{}`", call)));
                    return ir::Expr::poison(span);
                }
            }
        }
        // Each type argument must meet its bounds.
        for (&p, t) in self.fns[f].tparams.clone().iter().zip(&targs) {
            for b in self.tparams[p as usize].bounds.clone() {
                if !t.is_poison() && !self.satisfies(t, b) {
                    let tn = self.show(t);
                    let bn = self.bound_name(b);
                    let pspan = self.tparams[p as usize].span;
                    let pname = self.tparams[p as usize].name.clone();
                    let hint = if matches!(b, Bound::Iface(_)) {
                        format!("`{}` would need `implements {}`", tn, bn)
                    } else {
                        format!("`{}` values cannot be compared", tn)
                    };
                    let mut d = Diagnostic::new("E0130", format!("`{}` does not implement `{}`, which `{}` requires", tn, bn, fname), span, hint).related(pspan, format!("`{}` must implement `{}`", pname, bn));
                    if let Bound::Iface(i) = b {
                        d = self.say_implements(d, t, i);
                    }
                    self.err(d);
                    return ir::Expr::poison(span);
                }
            }
        }
        let ret = self.fns[f].ret.clone();
        let ret = self.subst(&ret, &subst);
        if self.fns[f].is_unsafe && !self.cur.unsafe_ok {
            let fname = self.fns[f].name.clone();
            self.err(Diagnostic::new("E0602", format!("`{}` is an unsafe function", fname), span, "call it inside an `unsafe { }` block, or from an `unsafe fn`"));
        }
        if self.fns[f].blocking {
            let fname = self.fns[f].name.clone();
            self.blocking_call(&fname, span);
        }
        if self.fns[f].is_async {
            // A closure may start a task and give it back, as a handler with state does:
            // `(req) => serve(req, app)`; but not one that runs on a worker thread.
            if self.cur.on_worker && !self.cur.is_async {
                if self.bad_await {
                    return ir::Expr::poison(span);
                }
                let fname = self.fns[f].name.clone();
                let what = format!("`{}` is async", fname);
                let label = match self.blocking_twin(f) {
                    Some(twin) => format!("call `{}`, which waits on the worker thread, or start the task outside `spawn`", twin),
                    None => "start the task outside `spawn`, in async code".to_string(),
                };
                self.worker_task_error(&what, span, label);
                return ir::Expr::poison(span);
            }
            if !self.cur.is_async && self.cur.fn_name != "closure" {
                if self.bad_await {
                    return ir::Expr::poison(span);
                }
                let fname = self.fns[f].name.clone();
                // The standard library pairs an async `x` with a `@blocking` `x_blocking`
                // (docs/std/api-guidelines.md); name it when there is one.
                let label = match self.blocking_twin(f) {
                    Some(twin) => format!("make the calling function `async fn` and `await` the result, or call `{}`, which waits on this thread", twin),
                    None => "make the calling function `async fn` and `await` the result".to_string(),
                };
                self.err(Diagnostic::new("E0704", format!("`{}` is async, so it can only be called from an async function", fname), span, label));
                return ir::Expr::poison(span);
            }
            return self.mk(K::Call(f, targs, a, order), Ty::Task(Box::new(ret)), span);
        }
        self.mk(K::Call(f, targs, a, order), ret, span)
    }

    /// The `@blocking` function or method `x_blocking` declared beside the async `x` that
    /// `f` is, if there is one that may be called from here.
    fn blocking_twin(&self, f: usize) -> Option<String> {
        let name = format!("{}_blocking", self.fns[f].name);
        let twin = match &self.fns[f].owner {
            Some(Ty::Struct(id)) => self.structs[*id].methods.get(&name).copied(),
            Some(Ty::Enum(id)) => self.enums[*id].methods.get(&name).copied(),
            Some(_) => None,
            None => match self.own_items.get(self.module_at(self.fns[f].span))?.get(&name) {
                Some((Sym::Fn(t), true, _)) => Some(*t),
                _ => None,
            },
        }?;
        let callable = self.fns[f].owner.is_none() || self.fns[twin].public || self.module_at(self.fns[twin].span) == self.cur_module;
        (self.fns[twin].blocking && callable).then_some(name)
    }

    /// E0704 for a task started in a closure given to `spawn`: async tasks, timers and waits on
    /// sockets belong to the event loop's thread, and a worker thread starting one would
    /// change the loop's lists while it runs.
    fn worker_task_error(&mut self, what: &str, span: Span, label: String) {
        self.err(Diagnostic::new("E0704", format!("{}, so it cannot be called in a closure given to `spawn`, which runs on a worker thread", what), span, label));
    }

    /// A call to something that may wait on I/O.
    fn blocking_call(&mut self, what: &str, span: Span) {
        match self.cur.blocking {
            Blocking::Allowed => {}
            Blocking::Async => self.err(Diagnostic::new(
                "E0703",
                format!("`{}` may wait, which would stop every other task", what),
                span,
                "run it on a worker thread with `spawn`, or use an async version",
            )),
            Blocking::NeedsAttr(at) => {
                let (line, _) = self.src.line_col(at);
                let indent: String = self.src.line_text_at(at).chars().take_while(|c| c.is_whitespace()).collect();
                let fname = if self.outer.is_empty() { self.cur.fn_name.clone() } else { self.outer[0].fn_name.clone() };
                self.err(
                    Diagnostic::new("E0702", format!("`{}` may wait, so `{}` must be marked `@blocking`", what, fname), span, "this call may wait on I/O")
                        .fix(format!("add `@blocking` before `fn {}` on line {}", fname, line), vec![edit(Span::empty_at(at), format!("@blocking\n{}", indent))]),
                );
            }
        }
    }

    /// The `T` behind `await`, which may stand only in an async function.
    fn await_expr(&mut self, x: &ast::Expr, span: Span, exp: Option<&Ty>) -> ir::Expr {
        let want = exp.map(|t| Ty::Task(Box::new(t.clone())));
        if !self.cur.kids.is_empty() {
            self.err(Diagnostic::new("E0405", "`await` cannot be used in a children block", span, "wait for the value before the call, and use it in the block"));
            self.expr(x, want.as_ref());
            return ir::Expr::poison(span);
        }
        if !self.cur.is_async || self.cur.inline_closures > 0 {
            let why = if self.cur.inline_closures > 0 || !self.outer.is_empty() { "a closure" } else { "a function that is not `async`" };
            self.err(Diagnostic::new("E0701", format!("`await` cannot be used inside {}", why), span, "only an `async fn` can wait for a task"));
            // The operand is still checked, but calling an async function there is the same mistake.
            let was = std::mem::replace(&mut self.bad_await, true);
            self.expr(x, want.as_ref());
            self.bad_await = was;
            return ir::Expr::poison(span);
        }
        let v = self.expr(x, want.as_ref());
        match v.ty.clone() {
            Ty::Task(t) => {
                let v = self.consume(v);
                self.cur.awaits += 1;
                self.mk(K::Await(Box::new(v)), *t, span)
            }
            Ty::Poison => ir::Expr::poison(span),
            other => {
                let shown = self.show(&other);
                self.err(Diagnostic::new("E0708", format!("`await` needs a task, found `{}`", shown), x.span, "a task comes from calling an `async fn`, `spawn` or `time.sleep`"));
                ir::Expr::poison(span)
            }
        }
    }

    /// A method of `Atomic<T>`. Every operation is sequentially consistent.
    fn atomic_method(&mut self, recv: ir::Expr, inner: Ty, m: &str, mspan: Span, args: &[ast::Arg], span: Span) -> ir::Expr {
        let int = inner.is_int();
        let (b, params, rt): (Builtin, usize, Ty) = match m {
            "load" => (Builtin::AtomicLoad, 0, inner.clone()),
            "store" => (Builtin::AtomicStore, 1, Ty::Void),
            "swap" => (Builtin::AtomicSwap, 1, inner.clone()),
            "compare_exchange" => (Builtin::AtomicCompareExchange, 2, Ty::Bool),
            "fetch_add" if int => (Builtin::AtomicFetchAdd, 1, inner.clone()),
            "fetch_sub" if int => (Builtin::AtomicFetchSub, 1, inner.clone()),
            "fetch_max" if int => (Builtin::AtomicFetchMax, 1, inner.clone()),
            "fetch_min" if int => (Builtin::AtomicFetchMin, 1, inner.clone()),
            _ => {
                let has = if int || inner.is_poison() {
                    "`load`, `store`, `swap`, `compare_exchange`, `fetch_add`, `fetch_sub`, `fetch_max` and `fetch_min`"
                } else {
                    "`load`, `store`, `swap` and `compare_exchange`"
                };
                let what = self.show(&Ty::Atomic(Box::new(inner)));
                self.err(Diagnostic::new("E0103", format!("an `{}` has no method `{}`", what, m), mspan, format!("it has {}", has)));
                return ir::Expr::poison(span);
            }
        };
        if args.len() != params {
            self.arity_error(&format!("`{}`", m), params, args.len(), span);
            return ir::Expr::poison(span);
        }
        let mut out = vec![ir::Arg { expr: recv, mode: ParamMode::Read }];
        for a in args {
            self.no_named(a);
            let v = self.expr_as(&a.value, &inner);
            out.push(ir::Arg { expr: v, mode: ParamMode::Read });
        }
        self.mk(K::Builtin(b, out), rt, span)
    }

    /// What a mutex or channel holds is reached from several threads.
    fn check_sync_inner(&mut self, t: &Ty, span: Span) {
        if let Ty::Atomic(inner) = t {
            if !inner.is_poison() && !matches!(**inner, Ty::Int(_) | Ty::Bool) {
                let shown = self.show(inner);
                self.err(Diagnostic::new("E0130", format!("an `Atomic` cannot hold `{}`", shown), span, "an `Atomic` holds an integer type or `bool`; put other values in a `Mutex`"));
            }
            return;
        }
        let (Ty::Mutex(inner) | Ty::Channel(inner) | Ty::RwLock(inner)) = t else { return };
        if inner.is_poison() || self.sendable(inner, &mut HashSet::new()) {
            return;
        }
        let (shown, what) = (self.show(inner), self.show(t));
        self.err(Diagnostic::new("E0706", format!("a `{}` cannot hold `{}`", what, shown), span, "its value may be used from another thread, so it cannot hold views, `shared mut` or `weak` handles, closures or tasks"));
    }

    /// Whether a value may move to another thread: no views, `shared mut`, `weak`, closures or tasks.
    fn sendable(&self, t: &Ty, seen: &mut HashSet<usize>) -> bool {
        match t {
            Ty::Shared(e, false) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) => self.sendable(e, seen),
            Ty::Shared(_, true) | Ty::Weak(..) | Ty::Fn(..) | Ty::Task(_) | Ty::Str | Ty::Slice(_) | Ty::Iter(_) | Ty::Param(_) | Ty::Any(_) | Ty::Ptr(_) | Ty::Arena => false,
            Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Set(e) => self.sendable(e, seen),
            Ty::Result(a, b) | Ty::Map(a, b) => self.sendable(a, seen) && self.sendable(b, seen),
            Ty::Tuple(ts) => ts.iter().all(|t| self.sendable(t, seen)),
            Ty::Struct(id) => !seen.insert(*id) || self.structs[*id].fields.iter().all(|f| self.sendable(&f.ty, seen)),
            Ty::Enum(id) => !seen.insert(usize::MAX - *id) || self.enums[*id].variants.iter().all(|v| v.fields.iter().all(|f| self.sendable(&f.ty, seen))),
            // A C struct, like a Uni one, by its fields: one holding a raw pointer stays put.
            Ty::CNamed(n) => self.c_record(n).is_some_and(|r| r.fields.iter().all(|(_, t)| t.as_ref().is_ok_and(|t| self.sendable(t, seen)))),
            _ => true,
        }
    }

    /// `spawn(closure)`: runs the closure on a worker thread.
    fn spawn(&mut self, args: &[ast::Arg], span: Span) -> ir::Expr {
        let Some(a) = self.single_arg(args, "spawn", span) else { return ir::Expr::poison(span) };
        if !matches!(&a.value.kind, ast::ExprKind::Closure { params, .. } if params.is_empty()) {
            self.err(Diagnostic::new("E0706", "`spawn` needs a closure with no parameters, written here", a.value.span, "as in `spawn(() => work())`"));
            return ir::Expr::poison(span);
        }
        self.uses_async = true;
        self.spawn_closure = true;
        let c = self.expr(&a.value, None);
        self.spawn_closure = false;
        let ret = match &c.ty {
            Ty::Fn(_, r, _) => (**r).clone(),
            _ => return ir::Expr::poison(span),
        };
        if let K::Closure(lit) = &c.kind {
            for x in &lit.captures {
                // A captured view is already reported: the spawned closure owns its captures.
                if !x.ty.is_poison() && !is_view_type(&x.ty) && !self.sendable(&x.ty, &mut HashSet::new()) {
                    let shown = self.show(&x.ty);
                    let name = self.text(x.span);
                    self.err(Diagnostic::new(
                        "E0706",
                        format!("`{}` cannot move to another thread", name),
                        x.span,
                        format!("`{}` is not safe to share between threads; only owned values and `shared` (not `shared mut`) handles cross", shown),
                    ));
                    return ir::Expr::poison(span);
                }
            }
        }
        if !ret.is_poison() && !self.sendable(&ret, &mut HashSet::new()) {
            let shown = self.show(&ret);
            self.err(Diagnostic::new("E0706", format!("a spawned closure cannot return `{}`", shown), a.value.span, "its result comes back from another thread"));
            return ir::Expr::poison(span);
        }
        self.mk(K::Builtin(Builtin::Spawn, vec![ir::Arg { expr: c, mode: ParamMode::Own }]), Ty::Task(Box::new(ret)), span)
    }

    /// Binds type parameters of `f` in `pattern` by matching it against `actual`.
    fn unify(&self, pattern: &Ty, actual: &Ty, subst: &mut HashMap<u32, Ty>, own: &[u32]) {
        match (pattern, actual) {
            (Ty::Param(p), t) if own.contains(p) => {
                if !subst.contains_key(p) && !t.is_poison() && *t != Ty::Never {
                    subst.insert(*p, t.clone());
                }
            }
            (Ty::Slice(a), Ty::Slice(b) | Ty::List(b) | Ty::Array(b, _))
            | (Ty::List(a), Ty::List(b))
            | (Ty::Array(a, _), Ty::Array(b, _))
            | (Ty::Boxed(a), Ty::Boxed(b))
            | (Ty::Shared(a, _), Ty::Shared(b, _))
            | (Ty::Weak(a, _), Ty::Weak(b, _))
            | (Ty::Task(a), Ty::Task(b))
            | (Ty::Mutex(a), Ty::Mutex(b))
            | (Ty::Channel(a), Ty::Channel(b))
            | (Ty::RwLock(a), Ty::RwLock(b))
            | (Ty::Atomic(a), Ty::Atomic(b))
            | (Ty::Set(a), Ty::Set(b))
            | (Ty::Ptr(a), Ty::Ptr(b))
            | (Ty::Option(a), Ty::Option(b)) => self.unify(a, b, subst, own),
            (Ty::Map(a, e), Ty::Map(b, f)) => {
                self.unify(a, b, subst, own);
                self.unify(e, f, subst, own);
            }
            (Ty::Option(a), b) => self.unify(a, b, subst, own),
            (Ty::Result(a, e), Ty::Result(b, f)) => {
                self.unify(a, b, subst, own);
                self.unify(e, f, subst, own);
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
                for (x, y) in xs.iter().zip(ys) {
                    self.unify(x, y, subst, own);
                }
            }
            (Ty::Fn(xs, r1, _), Ty::Fn(ys, r2, _)) if xs.len() == ys.len() => {
                for (x, y) in xs.iter().zip(ys) {
                    self.unify(x, y, subst, own);
                }
                self.unify(r1, r2, subst, own);
            }
            (Ty::Struct(a), Ty::Struct(b)) => {
                if let (Some((ta, xs)), Some((tb, ys))) = (&self.structs[*a].template, &self.structs[*b].template) {
                    if ta == tb {
                        for (x, y) in xs.iter().zip(ys) {
                            self.unify(x, y, subst, own);
                        }
                    }
                }
            }
            (Ty::Enum(a), Ty::Enum(b)) => {
                if let (Some((ta, xs)), Some((tb, ys))) = (&self.enums[*a].template, &self.enums[*b].template) {
                    if ta == tb {
                        for (x, y) in xs.iter().zip(ys) {
                            self.unify(x, y, subst, own);
                        }
                    }
                }
            }
            (Ty::Str, Ty::String) => {}
            (p, Ty::Boxed(inner)) if !matches!(p, Ty::Boxed(_)) => self.unify(p, inner, subst, own),
            _ => {}
        }
    }

    fn unbound(&self, t: &Ty, subst: &HashMap<u32, Ty>, own: &[u32]) -> bool {
        match t {
            Ty::Param(p) => own.contains(p) && !subst.contains_key(p),
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Range(e) | Ty::Ptr(e) => self.unbound(e, subst, own),
            Ty::Result(a, b) => self.unbound(a, subst, own) || self.unbound(b, subst, own),
            Ty::Tuple(ts) => ts.iter().any(|t| self.unbound(t, subst, own)),
            Ty::Fn(ps, r, _) => ps.iter().any(|t| self.unbound(t, subst, own)) || self.unbound(r, subst, own),
            Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Set(e) => self.unbound(e, subst, own),
            Ty::Map(a, b) => self.unbound(a, subst, own) || self.unbound(b, subst, own),
            Ty::Struct(id) => self.structs[*id].template.as_ref().map(|(_, a)| a.iter().any(|t| self.unbound(t, subst, own))).unwrap_or(false),
            Ty::Enum(id) => self.enums[*id].template.as_ref().map(|(_, a)| a.iter().any(|t| self.unbound(t, subst, own))).unwrap_or(false),
            _ => false,
        }
    }

    /// Whether a generic struct named without type arguments takes them from the expected type
    /// or from the generic code it is written in.
    fn struct_target_known(&self, sid: usize, exp: Option<&Ty>) -> bool {
        if let Some(Ty::Struct(e)) = exp.map(|t| match t {
            Ty::Option(i) => &**i,
            o => o,
        }) {
            if self.structs[*e].template.as_ref().map(|(t, _)| *t == sid).unwrap_or(false) {
                return true;
            }
        }
        self.structs[sid].tparams.iter().all(|p| self.generic_scope.values().any(|q| q == p))
    }

    /// The instance of a generic struct whose type arguments the values of a literal's fields
    /// tell. Each value is looked at for its type only; the literal checks it again against the
    /// instance's field, which reports any error once.
    fn infer_struct_args(&mut self, sid: usize, fields: &[(ast::Ident, ast::Expr)]) -> Option<usize> {
        let params = self.structs[sid].tparams.clone();
        let mut subst = HashMap::new();
        for pass in 0..2 {
            for (name, value) in fields {
                let Some(f) = self.structs[sid].fields.iter().find(|f| f.name == name.name) else { continue };
                let ft = f.ty.clone();
                // Literals are typed after the other values, with what those told.
                if is_untyped_literal(value) != (pass == 1) {
                    continue;
                }
                if pass == 1 && !matches!(&ft, Ty::Param(p) if !subst.contains_key(p)) {
                    continue;
                }
                let before = self.diags.len();
                let v = self.expr(value, None);
                self.diags.truncate(before);
                self.unify(&ft, &v.ty, &mut subst, &params);
            }
        }
        if params.iter().any(|p| !subst.contains_key(p) || subst[p].is_poison()) {
            return None;
        }
        let targs: Vec<Ty> = params.iter().map(|p| subst[p].clone()).collect();
        Some(self.instance(sid, targs, Span::default()))
    }

    /// A generic struct named without type arguments takes them from the expected type.
    fn resolve_template_use(&mut self, sid: usize, exp: Option<&Ty>, span: Span) -> Option<usize> {
        if self.structs[sid].tparams.is_empty() {
            return Some(sid);
        }
        if let Some(Ty::Struct(e)) = exp.map(|t| match t {
            Ty::Option(i) => &**i,
            o => o,
        }) {
            if self.structs[*e].template.as_ref().map(|(t, _)| *t == sid).unwrap_or(false) {
                return Some(*e);
            }
        }
        // Inside the struct's own methods, its parameters are in scope.
        let params = self.structs[sid].tparams.clone();
        if params.iter().all(|p| self.generic_scope.values().any(|q| q == p)) {
            return Some(sid);
        }
        let name = self.structs[sid].decl.name.name.clone();
        let example = vec!["i64"; params.len()].join(", ");
        self.err(Diagnostic::new(
            "E0107",
            format!("cannot tell the type arguments of `{}`", name),
            span,
            format!("write them out, as in `{}<{}>`", name, example),
        ));
        None
    }

    /// A step of an iterator chain. Closures passed here are inlined into the chain's loop.
    fn iter_method(&mut self, recv: ir::Expr, name: &ast::Ident, args: &[ast::Arg], span: Span, map_to: Option<Ty>) -> ir::Expr {
        let Ty::Iter(cur) = recv.ty.clone() else { unreachable!() };
        let cur = *cur;
        let K::Iter(mut l) = recv.kind else { unreachable!() };
        let m = name.name.as_str();
        let want = |c: &mut Self, n: usize| -> bool {
            if args.len() != n {
                c.arity_error(&format!("`{}`", m), n, args.len(), span);
                return false;
            }
            true
        };
        match m {
            "map" | "filter" => {
                if !want(self, 1) {
                    return ir::Expr::poison(span);
                }
                let exp_ret = if m == "filter" { Some(Ty::Bool) } else { map_to };
                let (param, body) = self.inline_closure(&args[0].value, &cur, exp_ret.as_ref(), m);
                let ty = if m == "map" { body.ty.clone() } else { cur.clone() };
                let body = if m == "map" { self.consume(body) } else { body };
                let kind = if m == "map" { ir::StageKind::Map } else { ir::StageKind::Filter };
                l.stages.push(ir::Stage { kind, param, body: Some(body), ty: ty.clone() });
                self.mk(K::Iter(l), Ty::Iter(Box::new(ty)), span)
            }
            "enumerate" => {
                if !want(self, 0) {
                    return ir::Expr::poison(span);
                }
                let ty = Ty::Tuple(vec![I64, cur]);
                l.stages.push(ir::Stage { kind: ir::StageKind::Enumerate, param: None, body: None, ty: ty.clone() });
                self.mk(K::Iter(l), Ty::Iter(Box::new(ty)), span)
            }
            "take" | "skip" => {
                if !want(self, 1) {
                    return ir::Expr::poison(span);
                }
                self.no_named(&args[0]);
                let n = self.expr_as(&args[0].value, &I64);
                let kind = if m == "take" { ir::StageKind::Take } else { ir::StageKind::Skip };
                l.stages.push(ir::Stage { kind, param: None, body: Some(n), ty: cur.clone() });
                self.mk(K::Iter(l), Ty::Iter(Box::new(cur)), span)
            }
            "find" | "first" | "last" => {
                if !want(self, (m == "find") as usize) {
                    return ir::Expr::poison(span);
                }
                if m == "find" {
                    let (param, body) = self.inline_closure(&args[0].value, &cur, Some(&Ty::Bool), m);
                    l.stages.push(ir::Stage { kind: ir::StageKind::Filter, param, body: Some(body), ty: cur.clone() });
                }
                // A value of what is iterated stays there, and the chain gives a view of it, as
                // `first` of a list does. One made by a step is taken out of the loop, but not
                // from inside the pair `enumerate` puts it in, which only refers to it.
                if self.is_owned(&cur) && !makes_new(&l) && l.stages.iter().any(|s| s.kind == ir::StageKind::Map) && !self.copy_stage(&mut l, &cur, name, span) {
                    return ir::Expr::poison(span);
                }
                l.sink = Some(if m == "last" { ir::SinkKind::Last } else { ir::SinkKind::First });
                self.mk(K::Iter(l), Ty::Option(Box::new(cur)), span)
            }
            "to_list" | "sum" | "count" => {
                if !want(self, 0) {
                    return ir::Expr::poison(span);
                }
                let (sink, ty) = match m {
                    "to_list" => {
                        // Values that point into the list being iterated cannot become a new list's owned elements.
                        if self.is_owned(&cur) && !makes_new(&l) && !self.copy_stage(&mut l, &cur, name, span) {
                            return ir::Expr::poison(span);
                        }
                        (ir::SinkKind::ToList, Ty::List(Box::new(cur)))
                    }
                    "sum" => {
                        if !cur.is_numeric() && !cur.is_poison() {
                            let shown = self.show(&cur);
                            self.err(Diagnostic::new("E0104", format!("`sum` needs numbers, found `{}`", shown), name.span, "map the values to numbers first"));
                            return ir::Expr::poison(span);
                        }
                        (ir::SinkKind::Sum, cur)
                    }
                    _ => (ir::SinkKind::Count, I64),
                };
                l.sink = Some(sink);
                self.mk(K::Iter(l), ty, span)
            }
            "any" | "all" | "position" => {
                if !want(self, 1) {
                    return ir::Expr::poison(span);
                }
                let (param, body) = self.inline_closure(&args[0].value, &cur, Some(&Ty::Bool), m);
                let (sink, ty) = match m {
                    "any" => (ir::SinkKind::Any, Ty::Bool),
                    "all" => (ir::SinkKind::All, Ty::Bool),
                    _ => (ir::SinkKind::Position, Ty::Option(Box::new(I64))),
                };
                l.sink = Some(sink);
                l.param = param;
                l.body = Some(body);
                self.mk(K::Iter(l), ty, span)
            }
            _ => {
                let d = Diagnostic::new(
                    "E0103",
                    format!("iterators have no method `{}`", m),
                    name.span,
                    "iterators support `map`, `filter`, `enumerate`, `take`, `skip`, `to_list`, `find`, `position`, `first`, `last`, `sum`, `count`, `any` and `all`",
                );
                let d = self.say_meant(d, &Ty::Iter(Box::new(Ty::Poison)), Span::empty_at(name.span.lo), name, Some((span, args.len())), true);
                self.err(d);
                ir::Expr::poison(span)
            }
        }
    }

    /// Adds a step that copies the values of a chain, which belong to what it iterates or to an
    /// earlier step. False, with the error said, when they cannot be copied.
    fn copy_stage(&mut self, l: &mut ir::IterLoop, cur: &Ty, name: &ast::Ident, span: Span) -> bool {
        if self.uncopyable(cur) {
            let d = self.no_copy_error(cur, name.span, format!("`{}` copies the values, which still belong to what is iterated", name.name));
            self.err(d);
            return false;
        }
        self.push_scope();
        let id = self.hidden_local("item", cur.clone(), LocalKind::View, false, span);
        let srcs = self.view_sources(&l.seq);
        self.cur.locals[id].sources = srcs;
        self.pop_scope();
        let item = self.mk(K::Local(id), cur.clone(), span);
        let copy = self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: item, mode: ParamMode::Read }]), cur.clone(), span);
        l.stages.push(ir::Stage { kind: ir::StageKind::Map, param: Some(id), body: Some(copy), ty: cur.clone() });
        true
    }

    /// A one-parameter closure for an iterator step, checked in place so it can be inlined.
    fn inline_closure(&mut self, arg: &ast::Expr, param_ty: &Ty, exp: Option<&Ty>, method: &str) -> (Option<usize>, ir::Expr) {
        self.push_scope();
        let saved_loops = std::mem::replace(&mut self.cur.loops, 0);
        self.cur.inline_closures += 1;
        let kind = if self.is_owned(param_ty) { LocalKind::View } else { LocalKind::Owning };
        let result = match &arg.kind {
            ast::ExprKind::Closure { params, body, .. } => {
                if params.len() != 1 {
                    self.err(Diagnostic::new("E0136", format!("the closure passed to `{}` takes one parameter, found {}", method, params.len()), arg.span, "expected one parameter"));
                    (None, ir::Expr::poison(arg.span))
                } else {
                    let (pname, pty) = (&params[0].name, &params[0].ty);
                    if let Some(ms) = params[0].mode_span {
                        let word = self.text(ms).to_string();
                        self.err(
                            Diagnostic::new("E0215", format!("the closure passed to `{}` is given each value read-only, so it cannot take `{} {}`", method, word, pname.name), ms, format!("declared `{}` here", word))
                                .suggestion(format!("remove `{}`", word), vec![edit(Span { lo: ms.lo, hi: pname.span.lo }, "")]),
                        );
                    }
                    if let Some(t) = pty {
                        let declared = self.resolve_type(t);
                        if declared != *param_ty && !declared.is_poison() && !param_ty.is_poison() {
                            let a = self.show(&declared);
                            let b = self.show(param_ty);
                            self.err(Diagnostic::new("E0101", format!("expected `{}`, found `{}`", b, a), t.span(), format!("the values here are `{}`", b)));
                        }
                    }
                    let id = self.new_local(&pname.name, param_ty.clone(), kind, false, pname.span, None);
                    let v = match &**body {
                        ast::ClosureBody::Expr(e) => match exp {
                            Some(t) => self.expr_as(e, t),
                            None => self.expr(e, None),
                        },
                        ast::ClosureBody::Block(b) => {
                            let v = self.block_value(b, exp);
                            match exp {
                                Some(t) => self.coerce(v, t),
                                None => v,
                            }
                        }
                    };
                    (Some(id), v)
                }
            }
            _ => {
                // A `fn` value: called on each element.
                let id = self.new_local("_it", param_ty.clone(), kind, false, arg.span, None);
                let fty = Ty::Fn(vec![param_ty.clone()], Box::new(exp.cloned().unwrap_or(Ty::Poison)), Modes::READ);
                let f = self.expr(arg, if exp.is_some() { Some(&fty) } else { None });
                match f.ty.clone() {
                    Ty::Fn(ps, r, _) if ps.len() == 1 => {
                        let f = self.coerce(f, &Ty::Fn(vec![param_ty.clone()], r.clone(), Modes::READ));
                        let x = self.mk(K::Local(id), param_ty.clone(), arg.span);
                        let call = self.mk(K::CallValue(Box::new(f), vec![x]), (*r).clone(), arg.span);
                        let call = match exp {
                            Some(t) => self.coerce(call, t),
                            None => call,
                        };
                        (Some(id), call)
                    }
                    Ty::Poison => (Some(id), ir::Expr::poison(arg.span)),
                    other => {
                        let shown = self.show(&other);
                        self.err(Diagnostic::new("E0101", format!("`{}` needs a closure, found `{}`", method, shown), arg.span, "pass a closure such as `(x) => ...`"));
                        (Some(id), ir::Expr::poison(arg.span))
                    }
                }
            }
        };
        self.cur.inline_closures -= 1;
        self.cur.loops = saved_loops;
        self.pop_scope();
        result
    }

    fn param_method_call(&mut self, p: u32, recv: ir::Expr, base: &ast::Expr, name: &ast::Ident, args: &[ast::Arg], span: Span) -> ir::Expr {
        let pname = self.tparams[p as usize].name.clone();
        if name.name == "copy" && args.is_empty() {
            let t = recv.ty.clone();
            return self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), t, span);
        }
        let mut found = None;
        for b in self.tparams[p as usize].bounds.clone() {
            if let Bound::Iface(i) = b {
                if let Some(mi) = self.ifaces[i].methods.iter().position(|m| m.name == name.name) {
                    found = Some((i, mi));
                    break;
                }
            }
        }
        let Some((i, mi)) = found else {
            let pspan = self.tparams[p as usize].span;
            self.err(
                Diagnostic::new("E0103", format!("`{}` has no method `{}`", pname, name.name), name.span, format!("only methods of `{}`'s interfaces can be called", pname))
                    .related(pspan, format!("add an interface with `{}` to the bounds of `{}`", name.name, pname)),
            );
            for a in args {
                self.expr(&a.value, None);
            }
            return ir::Expr::poison(span);
        };
        if self.index.is_some() {
            self.index_iface_refs.push((i, mi, name.span));
        }
        let (out, ret, order) = self.iface_args(i, mi, recv, base, args, span, false);
        let mname = name.name.clone();
        self.mk(K::IfaceCall(mname, out, order), ret, span)
    }

    fn dyn_method_call(&mut self, i: usize, recv: ir::Expr, base: &ast::Expr, name: &ast::Ident, args: &[ast::Arg], span: Span) -> ir::Expr {
        // Every value has `copy`; the method table knows how.
        if name.name == "copy" && args.is_empty() && !self.ifaces[i].methods.iter().any(|m| m.name == "copy") {
            let t = Ty::Boxed(Box::new(Ty::Any(i)));
            return self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), t, span);
        }
        let Some(mi) = self.ifaces[i].methods.iter().position(|m| m.name == name.name) else {
            let iname = self.ifaces[i].name.clone();
            let ispan = self.ifaces[i].span;
            self.err(Diagnostic::new("E0103", format!("`any {}` has no method `{}`", iname, name.name), name.span, "unknown method").related(ispan, "interface declared here"));
            for a in args {
                self.expr(&a.value, None);
            }
            return ir::Expr::poison(span);
        };
        if self.index.is_some() {
            self.index_iface_refs.push((i, mi, name.span));
        }
        let (out, ret, order) = self.iface_args(i, mi, recv, base, args, span, true);
        self.mk(K::DynCall(i, mi, out, order), ret, span)
    }

    fn iface_args(&mut self, i: usize, mi: usize, recv: ir::Expr, base: &ast::Expr, args: &[ast::Arg], span: Span, dynamic: bool) -> (Vec<ir::Arg>, Ty, ir::Order) {
        let mname = self.ifaces[i].methods[mi].name.clone();
        let self_mode = self.ifaces[i].methods[mi].self_mode;
        let params = self.ifaces[i].methods[mi].params.clone();
        let defaults = self.ifaces[i].methods[mi].defaults.clone();
        let copied = self.ifaces[i].methods[mi].copied.clone();
        let ret = self.ifaces[i].methods[mi].ret.clone();
        let mspan = self.ifaces[i].methods[mi].span;
        let is_async = self.ifaces[i].methods[mi].is_async;
        if self.ifaces[i].methods[mi].blocking {
            self.blocking_call(&mname, span);
        }
        let ret = if is_async { Ty::Task(Box::new(ret)) } else { ret };
        if self_mode == ParamMode::Mut {
            if !is_place(&recv) {
                self.err(Diagnostic::new("E0205", format!("`{}` modifies its receiver, which must be a variable", mname), base.span, "this is a temporary value"));
            } else {
                self.check_mutable(&recv, base.span, Some(&format!("`{}` modifies it here", mname)));
            }
        }
        if is_async && !self.cur.is_async && self.cur.on_worker && !self.bad_await {
            self.worker_task_error(&format!("`{}` is async", mname), span, "start the task outside `spawn`, in async code".to_string());
        } else if is_async && !self.cur.is_async && self.cur.fn_name != "closure" && !self.bad_await {
            self.err(Diagnostic::new("E0704", format!("`{}` is async, so it can only be called from an async function", mname), span, "make the calling function `async fn` and `await` the result"));
        }
        // The task of an async method keeps a copy of its receiver. Through `any I` the method
        // table makes that copy, as only it knows the type. `own self` takes the value itself.
        let recv = if self_mode == ParamMode::Own {
            ir::Arg { expr: self.consume(recv), mode: ParamMode::Own }
        } else if is_async && !dynamic && !recv.ty.is_poison() {
            let t = recv.ty.clone();
            let rspan = recv.span;
            ir::Arg { expr: self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), t, rspan), mode: ParamMode::Own }
        } else {
            ir::Arg { expr: recv, mode: self_mode }
        };
        let mut out = vec![recv];
        // Arguments in order, then by name; defaults fill the rest. They are worked out as
        // they are written, the receiver first and the defaults last.
        let mut slots: Vec<Option<&ast::Arg>> = vec![None; params.len()];
        let mut written = vec![0];
        let mut pos = 0;
        for a in args {
            match &a.name {
                None => {
                    if pos >= params.len() {
                        self.arity_error(&format!("`{}`", mname), params.len(), args.len(), span);
                        return (out, ret, vec![]);
                    }
                    slots[pos] = Some(a);
                    written.push(pos + 1);
                    pos += 1;
                }
                Some(n) => match params.iter().position(|p| p.0 == n.name) {
                    Some(k) if slots[k].is_none() => {
                        slots[k] = Some(a);
                        written.push(k + 1);
                    }
                    Some(_) => self.err(Diagnostic::new("E0102", format!("`{}` is given twice", n.name), n.span, "given again here")),
                    None => self.err(Diagnostic::new("E0103", format!("`{}` has no parameter named `{}`", mname, n.name), n.span, "unknown parameter").related(mspan, "declared here")),
                },
            }
        }
        for (k, (pname, mode, ty)) in params.into_iter().enumerate() {
            let arg = match slots[k] {
                Some(a) => self.check_arg(&mname, &pname, mode, &ty, mspan, a, None),
                None => match defaults[k] {
                    Some(def) => {
                        // A default is written where the interface is, and checked there.
                        let saved = std::mem::replace(&mut self.cur, Ctx::global());
                        let home = self.module_at(def.span);
                        let prev = self.enter(home);
                        let mut v = self.expr_as(def, &ty);
                        self.enter(prev);
                        self.cur = saved;
                        v.span = span;
                        ir::Arg { expr: v, mode: if mode == ParamMode::Mut { ParamMode::Read } else { mode } }
                    }
                    None => {
                        self.err(Diagnostic::new("E0102", format!("missing argument `{}` for `{}`", pname, mname), span, format!("`{}` is needed", pname)).related(mspan, "declared here"));
                        ir::Arg { expr: ir::Expr::poison(span), mode }
                    }
                },
            };
            let arg = match &copied[k] {
                Some(t) if !arg.expr.ty.is_poison() => {
                    let aspan = arg.expr.span;
                    if matches!(t, Ty::Shared(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_)) {
                        ir::Arg { expr: self.consume(arg.expr), mode: ParamMode::Own }
                    } else if self.category(&arg.expr) == Cat::Owned && arg.expr.ty == *t {
                        ir::Arg { expr: arg.expr, mode: ParamMode::Own }
                    } else {
                        ir::Arg { expr: self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: arg.expr, mode: ParamMode::Read }]), t.clone(), aspan), mode: ParamMode::Own }
                    }
                }
                _ => arg,
            };
            out.push(arg);
        }
        let order = ir::order_of(&written, out.len());
        (out, ret, order)
    }

    /// Matches arguments to a user function's parameters, checking each in its mode, and
    /// gives the order they are worked out in: as written, the receiver first and the
    /// defaults last.
    fn call_args(&mut self, f: usize, args: &[ast::Arg], span: Span, receiver: Option<ir::Arg>, subst: &mut HashMap<u32, Ty>) -> (Vec<ir::Arg>, ir::Order) {
        let own_params = self.fns[f].tparams.clone();
        let fname = self.fns[f].name.clone();
        let skip = if receiver.is_some() { 1 } else { 0 };
        let nparams = self.fns[f].params.len() - skip.min(self.fns[f].params.len());
        let mut slots: Vec<Option<&ast::Arg>> = vec![None; nparams];
        let mut written: Vec<usize> = (0..skip).collect();
        let mut pos = 0;
        let mut ok = true;
        // A block after the arguments fills a last parameter of type `List<T>`, whatever the
        // arguments before it (SPEC.md section 8.2).
        let last_list = nparams > 0 && matches!(self.fns[f].params.last().map(|p| &p.ty), Some(Ty::List(_)));
        let kids = args.last().filter(|a| last_list && kids_block(a).is_some());
        let plain = if kids.is_some() { &args[..args.len() - 1] } else { args };
        for a in plain {
            match &a.name {
                None => {
                    if pos >= nparams {
                        ok = false;
                        break;
                    }
                    slots[pos] = Some(a);
                    written.push(skip + pos);
                    pos += 1;
                }
                Some(n) => {
                    let idx = self.fns[f].params[skip..].iter().position(|p| p.name == n.name);
                    match idx {
                        Some(i) if slots[i].is_none() => {
                            slots[i] = Some(a);
                            written.push(skip + i);
                        }
                        Some(_) => {
                            self.err(Diagnostic::new("E0102", format!("`{}` is given twice", n.name), n.span, "given again here"));
                        }
                        None => {
                            let cands: Vec<(String, Option<Span>)> = self.fns[f].params[skip..].iter().map(|p| (p.name.clone(), Some(p.name_span))).collect();
                            let mut d = Diagnostic::new("E0103", format!("`{}` has no parameter named `{}`", fname, n.name), n.span, "unknown parameter");
                            if let Some((best, at)) = closest(&n.name, &cands) {
                                if let Some(at) = at {
                                    d = d.related(at, "a similar parameter is declared here");
                                }
                                let line = self.line_of(n.span);
                                d = d.suggestion(format!("change `{}` to `{}` on line {}", n.name, best, line), vec![edit(n.span, best.clone())]);
                            }
                            self.err(d);
                        }
                    }
                }
            }
        }
        if let (Some(k), true) = (kids, ok) {
            let i = nparams - 1;
            if slots[i].is_some() {
                let pname = self.fns[f].params[skip + i].name.clone();
                self.err(Diagnostic::new("E0102", format!("`{}` is given twice", pname), k.value.span, format!("the block after the call gives `{}`, which is given before it too", pname)));
            } else {
                slots[i] = Some(k);
                written.push(skip + i);
            }
        }
        if !ok {
            self.arity_error(&format!("`{}`", fname), nparams, args.len(), span);
            return (vec![], vec![]);
        }
        let mut out: Vec<ir::Arg> = vec![];
        if let Some(r) = receiver {
            // An async method's task keeps a copy of a read-only receiver too.
            let r = if r.mode == ParamMode::Read { self.copy_for_task(f, 0, r, subst) } else { r };
            out.push(r);
        }
        // Arguments are checked in three rounds, each knowing the type arguments the one before
        // found: the arguments given, except closures whose type waits on a type parameter; then
        // those closures, with the parameter types known by then, their results telling the
        // type parameters that appear only there; then the defaults.
        let is_closure = |a: &ast::Arg| matches!(a.value.kind, ast::ExprKind::Closure { .. } | ast::ExprKind::AsyncClosure(_));
        let mut done: Vec<Option<ir::Arg>> = (0..nparams).map(|_| None).collect();
        let mut later = vec![];
        for i in 0..nparams {
            let Some(a) = slots[i] else { continue };
            let p_name = self.fns[f].params[skip + i].name.clone();
            let p_mode = self.fns[f].params[skip + i].mode;
            let p_ty = self.fns[f].params[skip + i].ty.clone();
            let p_span = self.fns[f].params[skip + i].span;
            let pre = if self.unbound(&p_ty, subst, &own_params) {
                if is_closure(a) && matches!(p_ty, Ty::Fn(..)) {
                    later.push(i);
                    continue;
                }
                let v = match (kids_block(a), &p_ty) {
                    (Some(b), Ty::List(_)) => self.children_block(b, None, &p_name, p_span, a.value.span),
                    _ => self.expr(&a.value, None),
                };
                self.unify(&p_ty, &v.ty, subst, &own_params);
                Some(v)
            } else {
                None
            };
            let p_ty = self.subst(&p_ty, subst);
            let arg = self.check_arg(&fname, &p_name, p_mode, &p_ty, p_span, a, pre);
            done[i] = Some(self.copy_for_task(f, skip + i, arg, subst));
        }
        // A closure whose parameters wait on a type parameter goes after the closures that can
        // tell it: `Stream(run: (out) => ..., each: (mut me, line: String) => ...)`.
        let mut ordered = vec![];
        let mut left = later;
        while !left.is_empty() {
            let pick = left.iter().position(|&i| {
                let a = slots[i].unwrap();
                let p_ty = self.fns[f].params[skip + i].ty.clone();
                !self.closure_waits(a, &p_ty, subst, &own_params)
            });
            let i = left.remove(pick.unwrap_or(0));
            ordered.push(i);
            if pick.is_none() {
                // None can be checked yet: the first is, and reports what it waits on.
                break;
            }
        }
        ordered.extend(left);
        for i in ordered {
            let a = slots[i].unwrap();
            let p_name = self.fns[f].params[skip + i].name.clone();
            let p_mode = self.fns[f].params[skip + i].mode;
            let p_ty = self.fns[f].params[skip + i].ty.clone();
            let p_span = self.fns[f].params[skip + i].span;
            self.closure_params_known(a, &p_ty, subst, &own_params, &fname);
            let hint = self.closure_hint(&p_ty, subst, &own_params);
            if p_mode == ParamMode::Read && matches!(a.value.kind, ast::ExprKind::Closure { .. }) {
                self.borrow_closure = true;
            }
            let v = self.expr(&a.value, Some(&hint));
            self.borrow_closure = false;
            self.unify(&p_ty, &v.ty, subst, &own_params);
            if self.unbound(&p_ty, subst, &own_params) {
                // `call_expr` says which type parameter is still unknown.
                done[i] = Some(ir::Arg { expr: ir::Expr::poison(a.value.span), mode: p_mode });
                continue;
            }
            let p_ty = self.subst(&p_ty, subst);
            let arg = self.check_arg(&fname, &p_name, p_mode, &p_ty, p_span, a, Some(v));
            done[i] = Some(self.copy_for_task(f, skip + i, arg, subst));
        }
        for i in 0..nparams {
            let p_name = self.fns[f].params[skip + i].name.clone();
            let p_mode = self.fns[f].params[skip + i].mode;
            let p_ty = self.fns[f].params[skip + i].ty.clone();
            let p_span = self.fns[f].params[skip + i].span;
            let p_default = self.fns[f].params[skip + i].default;
            match done[i].take() {
                Some(arg) => out.push(arg),
                None => match p_default {
                    Some(def) => {
                        let p_ty = self.subst(&p_ty, subst);
                        // A default is written where the function is, and checked there.
                        let saved = std::mem::replace(&mut self.cur, Ctx::global());
                        let home = self.module_at(def.span);
                        let prev = self.enter(home);
                        let mut v = self.expr_as(def, &p_ty);
                        self.enter(prev);
                        self.cur = saved;
                        v.span = span;
                        let arg = ir::Arg { expr: v, mode: if p_mode == ParamMode::Mut { ParamMode::Read } else { p_mode } };
                        let arg = self.copy_for_task(f, skip + i, arg, subst);
                        out.push(arg);
                    }
                    None => {
                        self.err(
                            Diagnostic::new("E0102", format!("missing argument `{}` for `{}`", p_name, fname), span, format!("`{}` is needed", p_name))
                                .related(p_span, "parameter declared here"),
                        );
                        out.push(ir::Arg { expr: ir::Expr::poison(span), mode: p_mode });
                    }
                },
            }
        }
        self.mut_overlap(&mut out, span);
        let order = ir::order_of(&written, out.len());
        (out, order)
    }

    /// Mutable arguments must not overlap any other argument. A plain value is copied in
    /// every mode (SPEC.md section 8.1), so it may come from what a `mut` argument changes:
    /// the copy is made when the arguments are worked out, never a pointer into the place.
    fn mut_overlap(&mut self, out: &mut [ir::Arg], span: Span) {
        let roots: Vec<(Option<usize>, ParamMode, Span)> = out.iter().map(|a| (place_root(&a.expr), a.mode, a.expr.span)).collect();
        for (j, (rj, mj, _)) in roots.iter().enumerate() {
            let copied = matches!(*mj, ParamMode::Read | ParamMode::Own) && is_plain_copy(&out[j].expr.ty, self);
            if copied && rj.is_some() && roots.iter().any(|(r, m, _)| *m == ParamMode::Mut && r == rj) {
                let arg = std::mem::replace(&mut out[j].expr, ir::Expr::poison(span));
                let (t, s) = (arg.ty.clone(), arg.span);
                out[j].expr = self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: arg, mode: ParamMode::Read }]), t, s);
            }
        }
        for (i, (ri, mi, si)) in roots.iter().enumerate() {
            if *mi != ParamMode::Mut {
                continue;
            }
            let Some(ri) = ri else { continue };
            for (j, (rj, mj, sj)) in roots.iter().enumerate() {
                // Fields are separate: `self.tree.compute(mut self.texts)` changes two places.
                let disjoint = || fields_disjoint(&place_fields(&out[i].expr), &place_fields(&out[j].expr));
                if i != j && *rj == Some(*ri) && !(matches!(*mj, ParamMode::Read | ParamMode::Own) && is_plain_copy(&out[j].expr.ty, self)) && !disjoint() {
                    let name = self.cur.locals[*ri].name.clone();
                    self.err(
                        Diagnostic::new("E0208", format!("`{}` is passed as `mut` and also as another argument", name), *si, "passed as `mut` here")
                            .related(*sj, "also passed here"),
                    );
                    break;
                }
            }
        }
    }

    /// Whether closure argument `a` has a parameter with no written type whose expected type
    /// still waits on a type parameter of the call.
    fn closure_waits(&self, a: &ast::Arg, p_ty: &Ty, subst: &HashMap<u32, Ty>, own: &[u32]) -> bool {
        let params = match &a.value.kind {
            ast::ExprKind::Closure { params, .. } => params,
            ast::ExprKind::AsyncClosure(c) => match &c.kind {
                ast::ExprKind::Closure { params, .. } => params,
                _ => return false,
            },
            _ => return false,
        };
        let Ty::Fn(eps, _, _) = p_ty else { return false };
        eps.len() == params.len() && params.iter().zip(eps).any(|(p, ep)| p.ty.is_none() && self.unbound(ep, subst, own))
    }

    /// Reports each parameter of closure argument `a` that has no written type and whose
    /// expected type still waits on a type parameter of `fname`. Those type parameters are
    /// then taken as unknown for good, so the call reports nothing more about them.
    fn closure_params_known(&mut self, a: &ast::Arg, p_ty: &Ty, subst: &mut HashMap<u32, Ty>, own: &[u32], fname: &str) {
        let (params, is_async) = match &a.value.kind {
            ast::ExprKind::Closure { params, .. } => (params, false),
            ast::ExprKind::AsyncClosure(c) => match &c.kind {
                ast::ExprKind::Closure { params, .. } => (params, true),
                _ => return,
            },
            _ => return,
        };
        let Ty::Fn(eps, _, _) = p_ty else { return };
        if eps.len() != params.len() {
            return;
        }
        for (p, ep) in params.iter().zip(eps) {
            let name = &p.name;
            if p.ty.is_some() || !self.unbound(ep, subst, own) {
                continue;
            }
            let mut ps = vec![];
            self.params_in(ep, &mut ps);
            ps.retain(|p| own.contains(p) && !subst.contains_key(p));
            let Some(&first) = ps.first() else { continue };
            let tname = self.tparams[first as usize].name.clone();
            self.err(Diagnostic::new(
                "E0107",
                format!("cannot tell the type of closure parameter `{}`", name.name),
                name.span,
                format!("nothing else in the call tells `{}` of `{}`; write `{}({}: i64) => ...`, or `{}<i64>(...)`", tname, fname, if is_async { "async " } else { "" }, name.name, fname),
            ));
            for p in ps {
                subst.insert(p, Ty::Poison);
            }
        }
    }

    /// The type parameters `t` mentions.
    fn params_in(&self, t: &Ty, out: &mut Vec<u32>) {
        match t {
            Ty::Param(p) => {
                if !out.contains(p) {
                    out.push(*p);
                }
            }
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Range(e) | Ty::Iter(e) => self.params_in(e, out),
            Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Set(e) | Ty::Ptr(e) => self.params_in(e, out),
            Ty::Result(a, b) | Ty::Map(a, b) => {
                self.params_in(a, out);
                self.params_in(b, out);
            }
            Ty::Tuple(ts) => ts.iter().for_each(|t| self.params_in(t, out)),
            Ty::Fn(ps, r, _) => {
                ps.iter().for_each(|t| self.params_in(t, out));
                self.params_in(r, out);
            }
            Ty::Struct(id) => {
                if let Some((_, args)) = &self.structs[*id].template {
                    args.iter().for_each(|t| self.params_in(t, out));
                }
            }
            Ty::Enum(id) => {
                if let Some((_, args)) = &self.enums[*id].template {
                    args.iter().for_each(|t| self.params_in(t, out));
                }
            }
            _ => {}
        }
    }

    /// What a closure passed for a parameter of type `t` is checked against while some type
    /// parameters in `t` are unknown: the parts that are known, and `Poison` for the rest. A
    /// closure takes a `Poison` result as one to infer from its body; an unknown `Result` or
    /// optional keeps its shape, so that a plain value the closure returns is its success value.
    fn closure_hint(&mut self, t: &Ty, subst: &HashMap<u32, Ty>, own: &[u32]) -> Ty {
        let Ty::Fn(ps, r, m) = t else { return Ty::Poison };
        let mut hint = vec![];
        for p in ps {
            hint.push(if self.unbound(p, subst, own) { Ty::Poison } else { self.subst(p, subst) });
        }
        let r = self.result_hint(r, subst, own);
        Ty::Fn(hint, Box::new(r), *m)
    }

    fn result_hint(&mut self, r: &Ty, subst: &HashMap<u32, Ty>, own: &[u32]) -> Ty {
        if !self.unbound(r, subst, own) {
            return self.subst(r, subst);
        }
        match r {
            Ty::Task(inner) => Ty::Task(Box::new(self.result_hint(inner, subst, own))),
            Ty::Result(_, e) if !self.unbound(e, subst, own) => Ty::Result(Box::new(Ty::Poison), Box::new(self.subst(e, subst))),
            Ty::Option(_) => Ty::Option(Box::new(Ty::Poison)),
            _ => Ty::Poison,
        }
    }

    fn copy_for_task(&mut self, f: usize, i: usize, arg: ir::Arg, subst: &HashMap<u32, Ty>) -> ir::Arg {
        let Some(t) = self.fns[f].params[i].copied.clone() else { return arg };
        let t = self.subst(&t, subst);
        if arg.expr.ty.is_poison() {
            return arg;
        }
        let span = arg.expr.span;
        if matches!(t, Ty::Shared(..) | Ty::Mutex(_) | Ty::Channel(_) | Ty::RwLock(_) | Ty::Atomic(_)) {
            let e = self.consume(arg.expr);
            return ir::Arg { expr: e, mode: ParamMode::Own };
        }
        let e = if self.category(&arg.expr) == Cat::Owned && arg.expr.ty == t {
            arg.expr
        } else {
            self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: arg.expr, mode: ParamMode::Read }]), t, span)
        };
        ir::Arg { expr: e, mode: ParamMode::Own }
    }

    fn check_arg(&mut self, fname: &str, pname: &str, mode: ParamMode, pty: &Ty, pspan: Span, a: &ast::Arg, pre: Option<ir::Expr>) -> ir::Arg {
        match mode {
            ParamMode::Mut => {
                if let (None, Some(_), Ty::List(_)) = (&pre, kids_block(a), pty) {
                    self.err(Diagnostic::new("E0205", format!("a children block cannot be given to `{}`, which modifies `{}`", fname, pname), a.value.span, "the block makes a new list, which is not a variable").related(pspan, "declared `mut` here"));
                    return ir::Arg { expr: ir::Expr::poison(a.value.span), mode };
                }
                let v = match pre {
                    Some(v) => v,
                    None => self.expr(&a.value, Some(pty)),
                };
                if a.mut_span.is_none() {
                    let text = self.text(a.value.span);
                    let line = self.line_of(a.value.span);
                    self.err(
                        Diagnostic::new("E0202", format!("`{}` modifies its argument, so the call must say `mut`", fname), a.value.span, "passed without `mut`")
                            .related(pspan, "declared `mut` here")
                            .fix(format!("change `{}` to `mut {}` on line {}", text, text, line), vec![edit(a.value.span, format!("mut {}", text))]),
                    );
                }
                if v.ty != *pty && !v.ty.is_poison() && !pty.is_poison() {
                    let want = self.show(pty);
                    let found = self.show(&v.ty);
                    self.err(Diagnostic::new("E0101", format!("expected `{}`, found `{}`", want, found), a.value.span, format!("`{}` needs exactly {} `{}`", pname, article(&want), want)));
                    return ir::Arg { expr: ir::Expr::poison(a.value.span), mode };
                }
                if !is_place(&v) && !v.ty.is_poison() {
                    self.err(Diagnostic::new("E0205", "only a variable or one of its fields can be passed as `mut`", a.value.span, "this is a temporary value"));
                    return ir::Arg { expr: ir::Expr::poison(a.value.span), mode };
                }
                if a.mut_span.is_some() {
                    self.check_mutable(&v, a.value.span, Some(&format!("`{}` modifies it here", fname)));
                }
                ir::Arg { expr: v, mode }
            }
            _ => {
                if let Some(m) = a.mut_span {
                    let _ = pname;
                    self.err(
                        Diagnostic::new("E0203", format!("`{}` does not modify this argument, so the call must not say `mut`", fname), m, "remove `mut`")
                            .related(pspan, "declared without `mut` here")
                            .fix("remove `mut`", vec![edit(Span { lo: m.lo, hi: a.value.span.lo }, "")]),
                    );
                }
                if mode == ParamMode::Read && matches!(a.value.kind, ast::ExprKind::Closure { .. }) && matches!(pty, Ty::Fn(..)) {
                    self.borrow_closure = true;
                }
                if let (None, Some(_)) = (&pre, kids_block(a)) {
                    if !matches!(pty, Ty::List(_) | Ty::CFn(..) | Ty::Param(_)) && !self.contains_fn(pty) && !pty.is_poison() {
                        let shown = self.show(pty);
                        self.err(
                            Diagnostic::new("E0101", format!("a block after the call cannot give `{}`, which is {} `{}`", pname, article(&shown), shown), a.value.span, "it gives a function to a last parameter of type `fn()`, or the elements of one of type `List<T>`")
                                .related(pspan, "declared here"),
                        );
                        return ir::Arg { expr: ir::Expr::poison(a.value.span), mode };
                    }
                }
                let v = match (pre, kids_block(a), pty) {
                    (Some(v), _, _) => v,
                    (None, Some(b), Ty::List(elem)) => self.children_block(b, Some((**elem).clone()), pname, pspan, a.value.span),
                    (None, _, _) => self.expr(&a.value, Some(pty)),
                };
                let v = if mode == ParamMode::Read { self.element_views(v, pty) } else { v };
                let v = self.coerce(v, pty);
                self.borrow_closure = false;
                let v = if mode == ParamMode::Own { self.consume(v) } else { v };
                ir::Arg { expr: v, mode }
            }
        }
    }

    fn module_call(&mut self, m: &str, name: &ast::Ident, args: &[ast::Arg], span: Span) -> ir::Expr {
        if m == "bench" {
            // `bench.keep(value)`: the value, which the C compiler must assume is used, so
            // the work that made it is not optimized away in a benchmark.
            if name.name != "keep" {
                self.err(Diagnostic::new("E0505", format!("module `bench` has no function `{}`", name.name), name.span, "it has `keep`"));
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
            if args.len() != 1 {
                self.arity_error("`bench.keep`", 1, args.len(), span);
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
            let v = self.expr(&args[0].value, None);
            let v = self.consume(v);
            let ty = v.ty.clone();
            return self.mk(K::Builtin(Builtin::BenchKeep, vec![ir::Arg { expr: v, mode: ParamMode::Own }]), ty, span);
        }
        if m == "dev" {
            // For `uni dev`: where a running program may take new code, and the state it
            // hands from one version of itself to the next.
            match (name.name.as_str(), args.len()) {
                ("keep", 1) => {
                    let v = self.expr(&args[0].value, None);
                    let v = self.consume(v);
                    let ty = v.ty.clone();
                    return self.mk(K::Builtin(Builtin::DevKeep, vec![ir::Arg { expr: v, mode: ParamMode::Own }]), ty, span);
                }
                ("checkpoint", 0) => return self.mk(K::Builtin(Builtin::DevCheckpoint, vec![]), Ty::Void, span),
                ("checkpoint", 1) => {
                    let v = self.expr(&args[0].value, None);
                    if args[0].mut_span.is_none() {
                        let text = self.text(args[0].value.span);
                        self.err(
                            Diagnostic::new("E0202", "`dev.checkpoint` may put new state in its argument, so the call must say `mut`", args[0].value.span, "passed without `mut`")
                                .fix(format!("write `mut {}`", text), vec![edit(Span::empty_at(args[0].value.span.lo), "mut ")]),
                        );
                    }
                    if !is_place(&v) {
                        if !v.ty.is_poison() {
                            self.err(Diagnostic::new("E0205", "`dev.checkpoint` takes the variable that holds the program's state", args[0].value.span, "this is not a variable"));
                        }
                        return ir::Expr::poison(span);
                    }
                    self.check_mutable(&v, args[0].value.span, Some("`dev.checkpoint` may replace it here"));
                    return self.mk(K::Builtin(Builtin::DevCheckpoint, vec![ir::Arg { expr: v, mode: ParamMode::Mut }]), Ty::Void, span);
                }
                ("keep", n) | ("checkpoint", n) => {
                    self.arity_error(&format!("`dev.{}`", name.name), 1, n, span);
                    for a in args {
                        self.expr(&a.value, None);
                    }
                    return ir::Expr::poison(span);
                }
                _ => {
                    self.err(Diagnostic::new("E0505", format!("module `dev` has no function `{}`", name.name), name.span, "it has `keep` and `checkpoint`"));
                    return ir::Expr::poison(span);
                }
            }
        }
        if m == "time" {
            let (b, n, rt) = match name.name.as_str() {
                "sleep" => (Builtin::Sleep, 1, Ty::Task(Box::new(Ty::Void))),
                "sleep_blocking" => (Builtin::SleepBlocking, 1, Ty::Void),
                "now_ms" => (Builtin::NowMs, 0, I64),
                "now_us" => (Builtin::NowUs, 0, I64),
                _ => {
                    self.err(Diagnostic::new("E0505", format!("module `time` has no function `{}`", name.name), name.span, "it has `sleep`, `sleep_blocking`, `now_ms` and `now_us`"));
                    return ir::Expr::poison(span);
                }
            };
            self.uses_async = true;
            if args.len() != n {
                self.arity_error(&format!("`time.{}`", name.name), n, args.len(), span);
                return ir::Expr::poison(span);
            }
            // A closure may give back the task, as it may an async function's; but not one
            // that runs on a worker thread.
            if b == Builtin::Sleep && !self.cur.is_async && self.cur.on_worker {
                if self.bad_await {
                    return ir::Expr::poison(span);
                }
                self.worker_task_error("`time.sleep` returns a task", span, "use `time.sleep_blocking`, which waits on the worker thread".to_string());
                return ir::Expr::poison(span);
            }
            if b == Builtin::Sleep && !self.cur.is_async && self.cur.fn_name != "closure" {
                if self.bad_await {
                    return ir::Expr::poison(span);
                }
                self.err(Diagnostic::new(
                    "E0704",
                    "`time.sleep` returns a task, so it can only be used in an async function",
                    span,
                    "use `time.sleep_blocking` outside async code",
                ));
                return ir::Expr::poison(span);
            }
            if b == Builtin::SleepBlocking {
                self.blocking_call("time.sleep_blocking", span);
            }
            let mut out = vec![];
            for a in args {
                self.no_named(a);
                out.push(ir::Arg { expr: self.expr_as(&a.value, &I64), mode: ParamMode::Read });
            }
            return self.mk(K::Builtin(b, out), rt, span);
        }
        if m == "sys" && name.name == "contain_panic" {
            return self.contain_panic_call(args, span);
        }
        if m == "os" && name.name == "args" {
            if !args.is_empty() {
                self.arity_error("`os.args`", 0, args.len(), span);
            }
            return self.mk(K::Builtin(Builtin::OsArgs, vec![]), Ty::Slice(Box::new(Ty::Str)), span);
        }
        if m != "math" {
            let Some((f, params, rt, blocking)) = std_fn(m, &name.name) else {
                self.err(Diagnostic::new("E0505", format!("module `{}` has no function `{}`", m, name.name), name.span, format!("it has {}", std_names(m))));
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            };
            if blocking {
                self.blocking_call(&format!("{}.{}", m, name.name), span);
            }
            if args.len() != params.len() {
                self.arity_error(&format!("`{}.{}`", m, name.name), params.len(), args.len(), span);
                return ir::Expr::poison(span);
            }
            let mut out = vec![];
            for (a, t) in args.iter().zip(&params) {
                self.no_named(a);
                let x = self.expr(&a.value, Some(t));
                let x = self.element_views(x, t);
                let x = self.coerce(x, t);
                out.push(ir::Arg { expr: x, mode: ParamMode::Read });
            }
            return self.mk(K::Builtin(Builtin::Std(f), out), rt, span);
        }
        let (b, n) = match name.name.as_str() {
            "sqrt" => (Builtin::MathSqrt, 1),
            "abs" => (Builtin::MathAbs, 1),
            "floor" => (Builtin::MathFloor, 1),
            "ceil" => (Builtin::MathCeil, 1),
            "round" => (Builtin::MathRound, 1),
            "sin" => (Builtin::MathSin, 1),
            "cos" => (Builtin::MathCos, 1),
            "tan" => (Builtin::MathTan, 1),
            "atan2" => (Builtin::MathAtan2, 2),
            "exp" => (Builtin::MathExp, 1),
            "ln" => (Builtin::MathLn, 1),
            "pow" => (Builtin::MathPow, 2),
            "min" => (Builtin::MathMin, 2),
            "max" => (Builtin::MathMax, 2),
            "clamp" => (Builtin::MathClamp, 3),
            _ => {
                self.err(Diagnostic::new("E0505", format!("module `math` has no function `{}`", name.name), name.span, "not provided"));
                return ir::Expr::poison(span);
            }
        };
        if args.len() != n {
            self.arity_error(&format!("`math.{}`", name.name), n, args.len(), span);
            return ir::Expr::poison(span);
        }
        // f64 by default; f32 when the first argument is f32. A literal is an `f64`, an
        // integer one too (`math.sqrt(2)`). The smaller, the larger and the nearest within
        // limits are for integers as well: there the first argument that is not a literal
        // says the type, so `math.max(0, n)` is of `n`'s.
        let ordered = matches!(b, Builtin::MathMin | Builtin::MathMax | Builtin::MathClamp);
        let lead = if ordered { args.iter().position(|a| !is_number_literal(&a.value)).unwrap_or(0) } else { 0 };
        for a in args {
            self.no_named(a);
        }
        let first = self.expr(&args[lead].value, Some(&Ty::F64));
        let t = match &first.ty {
            Ty::Int(_) if ordered => first.ty.clone(),
            Ty::F32 => Ty::F32,
            _ => Ty::F64,
        };
        let mut first = Some(self.coerce(first, &t));
        let mut out = vec![];
        for (i, a) in args.iter().enumerate() {
            let x = if i == lead { first.take().unwrap() } else { self.expr_as(&a.value, &t) };
            out.push(ir::Arg { expr: x, mode: ParamMode::Read });
        }
        self.mk(K::Builtin(b, out), t, span)
    }

    /// `sys.contain_panic(task, fallback)`, for std/http.uni: a panic in `task`, an async
    /// function's task that has not run yet, or in a task started under it, fails that task
    /// instead of ending the program, and what awaits it gets `fallback()`, a named function
    /// (none for a `Task<void>`).
    fn contain_panic_call(&mut self, args: &[ast::Arg], span: Span) -> ir::Expr {
        if args.is_empty() || args.len() > 2 {
            self.arity_error("`sys.contain_panic`", 2, args.len(), span);
            return ir::Expr::poison(span);
        }
        self.no_named(&args[0]);
        let task = self.expr(&args[0].value, None);
        let Ty::Task(inner) = task.ty.clone() else {
            self.err(Diagnostic::new("E0505", "`sys.contain_panic` takes a task", args[0].value.span, "not a `Task`"));
            return ir::Expr::poison(span);
        };
        let mut out = vec![ir::Arg { expr: task, mode: ParamMode::Read }];
        if *inner != Ty::Void || args.len() == 2 {
            if args.len() != 2 {
                self.arity_error("`sys.contain_panic`", 2, args.len(), span);
                return ir::Expr::poison(span);
            }
            self.no_named(&args[1]);
            let ft = Ty::Fn(vec![], inner, Modes::READ);
            let f = self.expr(&args[1].value, Some(&ft));
            let f = self.coerce(f, &ft);
            if !matches!(f.kind, K::FnRef(..)) {
                self.err(Diagnostic::new("E0505", "the fallback of `sys.contain_panic` is a named function", args[1].value.span, "not a function's name"));
                return ir::Expr::poison(span);
            }
            out.push(ir::Arg { expr: f, mode: ParamMode::Read });
        }
        self.mk(K::Builtin(Builtin::Std(ir::StdFn::SysContainPanic), out), Ty::Void, span)
    }

    fn static_call(&mut self, ty: Ty, ty_span: Span, name: &ast::Ident, args: &[ast::Arg], span: Span, exp: Option<&Ty>, targs: Option<(&[ast::TypeExpr], Span)>) -> ir::Expr {
        if let Some((key, _)) = self.index.as_ref().and_then(|_| crate::builtin_doc::member(&ty, &name.name, true)) {
            self.index_builtin(key, name.span);
        }
        let shown = self.show(&ty);
        // Only a struct's own generic functions take type arguments after their name.
        if let Some((_, tspan)) = targs {
            let own = match &ty {
                Ty::Struct(sid) => self.structs[*sid].methods.get(&name.name).map(|&f| !self.own_tparams(f).is_empty()).unwrap_or(false),
                Ty::Poison => true,
                _ => false,
            };
            if !own {
                self.err(Diagnostic::new("E0103", format!("`{}.{}` does not take type arguments", shown, name.name), tspan, "it has no type parameters of its own"));
                return ir::Expr::poison(span);
            }
        }
        match &ty {
            Ty::Int(_) | Ty::F32 | Ty::F64 if name.name == "parse" => {
                let Some(a) = self.single_arg(args, "parse", span) else { return ir::Expr::poison(span) };
                let x = self.expr_as(&a.value, &Ty::Str);
                let rt = Ty::Result(Box::new(ty.clone()), Box::new(Ty::Error));
                return self.mk(K::Builtin(Builtin::Parse, vec![ir::Arg { expr: x, mode: ParamMode::Read }]), rt, span);
            }
            Ty::String if name.name == "from_utf8_lossy" => {
                let Some(a) = self.single_arg(args, "String.from_utf8_lossy", span) else { return ir::Expr::poison(span) };
                let x = self.expr_as(&a.value, &Ty::Slice(Box::new(Ty::Int(IntKind::U8))));
                return self.mk(K::Builtin(Builtin::Std(ir::StdFn::StringFromUtf8Lossy), vec![ir::Arg { expr: x, mode: ParamMode::Read }]), Ty::String, span);
            }
            Ty::String if name.name == "from_utf8" => {
                let Some(a) = self.single_arg(args, "String.from_utf8", span) else { return ir::Expr::poison(span) };
                let x = self.expr_as(&a.value, &Ty::Slice(Box::new(Ty::Int(IntKind::U8))));
                let rt = Ty::Result(Box::new(Ty::String), Box::new(Ty::Error));
                return self.mk(K::Builtin(Builtin::Std(ir::StdFn::StringFromUtf8), vec![ir::Arg { expr: x, mode: ParamMode::Read }]), rt, span);
            }
            Ty::String if name.name == "new" => {
                if !args.is_empty() {
                    self.arity_error("`String.new`", 0, args.len(), span);
                }
                return self.mk(K::Builtin(Builtin::StringNew, vec![]), Ty::String, span);
            }
            Ty::List(elem) => {
                let mut elem = (**elem).clone();
                if elem.is_poison() {
                    if let Some(Ty::List(e)) = exp.map(|t| match t {
                        Ty::Option(i) => &**i,
                        o => o,
                    }) {
                        elem = (**e).clone();
                    }
                }
                let lt = Ty::List(Box::new(elem.clone()));
                match name.name.as_str() {
                    "new" => {
                        if !args.is_empty() {
                            self.arity_error("`List.new`", 0, args.len(), span);
                        }
                        if elem.is_poison() {
                            return self.infer_error(span, "List");
                        }
                        return self.mk(K::Builtin(Builtin::ListNew, vec![]), lt, span);
                    }
                    // `List.of() { ... }`: the list a children block makes (SPEC.md section 8.2),
                    // or the list it is given.
                    "of" => {
                        let Some(a) = self.single_arg(args, "List.of", span) else { return ir::Expr::poison(span) };
                        let known = if elem.is_poison() { None } else { Some(elem.clone()) };
                        let v = match (kids_block(a), &known) {
                            (Some(b), _) => self.children_block(b, known.clone(), "items", name.span, a.value.span),
                            (None, Some(_)) => self.expr_as(&a.value, &lt),
                            (None, None) => self.expr(&a.value, None),
                        };
                        if !matches!(v.ty, Ty::List(_) | Ty::Poison) {
                            let shown = self.show(&v.ty);
                            self.err(Diagnostic::new("E0101", format!("`List.of` takes a list, found `{}`", shown), a.value.span, "write the elements in a block after `List.of()`"));
                            return ir::Expr::poison(span);
                        }
                        let mut v = self.consume(v);
                        v.span = span;
                        return v;
                    }
                    "with_capacity" => {
                        let Some(a) = self.single_arg(args, "with_capacity", span) else { return ir::Expr::poison(span) };
                        let n = self.expr_as(&a.value, &I64);
                        if elem.is_poison() {
                            return self.infer_error(span, "List");
                        }
                        return self.mk(K::Builtin(Builtin::ListWithCapacity, vec![ir::Arg { expr: n, mode: ParamMode::Read }]), lt, span);
                    }
                    "filled" => {
                        if args.len() != 2 {
                            self.arity_error("`List.filled`", 2, args.len(), span);
                            return ir::Expr::poison(span);
                        }
                        let v = if elem.is_poison() { self.expr(&args[0].value, None) } else { self.expr_as(&args[0].value, &elem) };
                        let elem = v.ty.clone();
                        if self.uncopyable(&elem) {
                            let d = self.no_copy_error(&elem, args[0].value.span, "`List.filled` copies its value");
                            self.err(d);
                            return ir::Expr::poison(span);
                        }
                        // An owned value is copied for every element but the last, which takes it.
                        let (v, mode) = if self.is_owned(&elem) { (self.consume(v), ParamMode::Own) } else { (v, ParamMode::Read) };
                        let n = self.expr_as(&args[1].value, &I64);
                        let lt = Ty::List(Box::new(elem));
                        return self.mk(
                            K::Builtin(Builtin::ListFilled, vec![ir::Arg { expr: v, mode }, ir::Arg { expr: n, mode: ParamMode::Read }]),
                            lt,
                            span,
                        );
                    }
                    _ => {}
                }
            }
            Ty::Arena if name.name == "new" => {
                self.need_unsafe("`Arena`", span);
                let Some(a) = self.single_arg(args, "Arena.new", span) else { return ir::Expr::poison(span) };
                let n = self.expr_as(&a.value, &I64);
                return self.mk(K::Builtin(Builtin::ArenaNew, vec![ir::Arg { expr: n, mode: ParamMode::Read }]), Ty::Arena, span);
            }
            Ty::Map(..) | Ty::Set(_) if name.name == "new" => {
                if !args.is_empty() {
                    self.arity_error(&format!("`{}.new`", if matches!(ty, Ty::Map(..)) { "Map" } else { "Set" }), 0, args.len(), span);
                }
                let mut t = ty.clone();
                if t.is_poison() {
                    if let Some(e) = exp.map(|t| match t {
                        Ty::Option(i) => &**i,
                        o => o,
                    }) {
                        if std::mem::discriminant(e) == std::mem::discriminant(&t) {
                            t = e.clone();
                        }
                    }
                }
                if t.is_poison() {
                    return self.infer_error(span, if matches!(ty, Ty::Map(..)) { "Map" } else { "Set" });
                }
                return self.mk(K::Builtin(Builtin::MapNew, vec![]), t, span);
            }
            Ty::Boxed(inner) if name.name == "new" => {
                let mut inner = (**inner).clone();
                if inner.is_poison() {
                    match exp {
                        Some(Ty::Boxed(t)) if matches!(**t, Ty::Any(_)) => {}
                        Some(Ty::Boxed(t)) => inner = (**t).clone(),
                        Some(Ty::Option(o)) => {
                            if let Ty::Boxed(t) = &**o {
                                inner = (**t).clone()
                            }
                        }
                        _ => {}
                    }
                }
                let Some(a) = self.single_arg(args, "Box.new", span) else { return ir::Expr::poison(span) };
                let v = if inner.is_poison() { self.expr(&a.value, None) } else { self.expr_as(&a.value, &inner) };
                let v = self.consume(v);
                let t = Ty::Boxed(Box::new(v.ty.clone()));
                return self.mk(K::Builtin(Builtin::BoxNew, vec![ir::Arg { expr: v, mode: ParamMode::Own }]), t, span);
            }
            Ty::Mutex(inner) if name.name == "new" => {
                let mut inner = (**inner).clone();
                if let (true, Some(Ty::Mutex(t))) = (inner.is_poison(), exp) {
                    inner = (**t).clone();
                }
                let Some(a) = self.single_arg(args, "Mutex.new", span) else { return ir::Expr::poison(span) };
                let v = if inner.is_poison() { self.expr(&a.value, None) } else { self.expr_as(&a.value, &inner) };
                let v = self.consume(v);
                self.uses_async = true;
                let t = Ty::Mutex(Box::new(v.ty.clone()));
                self.check_sync_inner(&t, span);
                return self.mk(K::Builtin(Builtin::MutexNew, vec![ir::Arg { expr: v, mode: ParamMode::Own }]), t, span);
            }
            Ty::RwLock(inner) if name.name == "new" => {
                let mut inner = (**inner).clone();
                if let (true, Some(Ty::RwLock(t))) = (inner.is_poison(), exp) {
                    inner = (**t).clone();
                }
                let Some(a) = self.single_arg(args, "RwLock.new", span) else { return ir::Expr::poison(span) };
                let v = if inner.is_poison() { self.expr(&a.value, None) } else { self.expr_as(&a.value, &inner) };
                let v = self.consume(v);
                self.uses_async = true;
                let t = Ty::RwLock(Box::new(v.ty.clone()));
                self.check_sync_inner(&t, span);
                return self.mk(K::Builtin(Builtin::RwLockNew, vec![ir::Arg { expr: v, mode: ParamMode::Own }]), t, span);
            }
            Ty::Atomic(inner) if name.name == "new" => {
                let mut inner = (**inner).clone();
                if let (true, Some(Ty::Atomic(t))) = (inner.is_poison(), exp) {
                    inner = (**t).clone();
                }
                let Some(a) = self.single_arg(args, "Atomic.new", span) else { return ir::Expr::poison(span) };
                let given = !inner.is_poison();
                let v = if given { self.expr_as(&a.value, &inner) } else { self.expr(&a.value, None) };
                self.uses_async = true;
                let t = Ty::Atomic(Box::new(v.ty.clone()));
                // A type written out was checked where it is written.
                if !given {
                    self.check_sync_inner(&t, a.value.span);
                }
                return self.mk(K::Builtin(Builtin::AtomicNew, vec![ir::Arg { expr: v, mode: ParamMode::Read }]), t, span);
            }
            Ty::Channel(inner) if name.name == "new" => {
                let mut t = Ty::Channel(inner.clone());
                if let (true, Some(e @ Ty::Channel(_))) = (inner.is_poison(), exp) {
                    t = e.clone();
                }
                if !args.is_empty() {
                    self.arity_error("`Channel.new`", 0, args.len(), span);
                }
                if t.is_poison() {
                    return self.infer_error(span, "Channel");
                }
                self.uses_async = true;
                self.check_sync_inner(&t, span);
                return self.mk(K::Builtin(Builtin::ChanNew, vec![]), t, span);
            }
            Ty::Struct(sid0) => {
                let sid = match self.resolve_template_use(*sid0, exp, span) {
                    Some(s) => s,
                    None => return ir::Expr::poison(span),
                };
                let sid = &sid;
                if let Some(&f) = self.structs[*sid].methods.get(&name.name) {
                    let list = if name.name == "from" { self.from_functions(&Ty::Struct(*sid)) } else { vec![] };
                    let f = if list.len() > 1 {
                        let tname = self.structs[*sid].name.clone();
                        match self.pick_from(&list, &tname, &Ty::Struct(*sid), args) {
                            Some(f) => f,
                            None => return ir::Expr::poison(span),
                        }
                    } else {
                        f
                    };
                    self.add_ref(Sym::Fn(f), name.span);
                    self.check_fn_visible(f, name.span, "used here");
                    if self.fns[f].params.first().map(|p| p.is_self).unwrap_or(false) {
                        self.err(Diagnostic::new(
                            "E0109",
                            format!("`{}` takes `self`, so it must be called on a value", name.name),
                            span,
                            format!("call it as `value.{}(...)`", name.name),
                        ));
                        return ir::Expr::poison(span);
                    }
                    let mut sub = self.struct_subst(*sid);
                    if let Some((ta, tspan)) = targs {
                        let own = self.own_tparams(f);
                        if own.len() != ta.len() {
                            self.err(Diagnostic::new(
                                "E0115",
                                format!("`{}` takes {} type argument{}, found {}", name.name, own.len(), if own.len() == 1 { "" } else { "s" }, ta.len()),
                                tspan,
                                "wrong number of type arguments",
                            ));
                            return ir::Expr::poison(span);
                        }
                        for (p, t) in own.iter().zip(ta) {
                            let t = self.resolve_type(t);
                            sub.insert(*p, t);
                        }
                    }
                    return self.call_expr(f, args, span, None, sub);
                }
            }
            Ty::Enum(eid) if !self.enums[*eid].tparams.is_empty() && self.enums[*eid].variants.iter().any(|v| v.name == name.name) && self.enum_target(*eid, exp) != Some(*eid) => {
                // `Tree.Node(1, ...)`: the type arguments come from the expected type, or else
                // from the values given.
                let tid = *eid;
                let inst = match self.enum_target(tid, exp) {
                    Some(i) => i,
                    None => {
                        let vi = self.enums[tid].variants.iter().position(|v| v.name == name.name).unwrap();
                        let ftys: Vec<Ty> = self.enums[tid].variants[vi].fields.iter().map(|f| f.ty.clone()).collect();
                        let params = self.enums[tid].tparams.clone();
                        let mut subst = HashMap::new();
                        for (a, ft) in args.iter().zip(&ftys) {
                            // Literals are typed later, with the type found from the others.
                            if is_untyped_literal(&a.value) {
                                continue;
                            }
                            // Looked at for its type only: it is checked again below, against the
                            // instance's field type, which reports any error once.
                            let before = self.diags.len();
                            let v = self.expr(&a.value, None);
                            self.unify(ft, &v.ty, &mut subst, &params);
                            self.diags.truncate(before);
                        }
                        for (a, ft) in args.iter().zip(&ftys) {
                            if is_untyped_literal(&a.value) {
                                if let Ty::Param(p) = ft {
                                    if !subst.contains_key(p) {
                                        let v = self.expr(&a.value, None);
                                        subst.insert(*p, v.ty.clone());
                                    }
                                }
                            }
                        }
                        if params.iter().any(|p| !subst.contains_key(p)) {
                            let n = self.enums[tid].decl.name.name.clone();
                            self.err(Diagnostic::new("E0107", format!("cannot tell the type arguments of `{}` here", n), span, format!("write them out, as in `{}<i64>.{}(...)`, or add a type annotation", n, name.name)));
                            return ir::Expr::poison(span);
                        }
                        let targs: Vec<Ty> = params.iter().map(|p| subst[p].clone()).collect();
                        self.enum_instance(tid, targs, span)
                    }
                };
                return self.static_call(Ty::Enum(inst), ty_span, name, args, span, exp, None);
            }
            Ty::Enum(eid) => {
                let eid = *eid;
                if let Some(vi) = self.enums[eid].variants.iter().position(|v| v.name == name.name) {
                    self.add_ref(Sym::Variant(eid, vi), name.span);
                    let ftys: Vec<(String, Ty)> = self.enums[eid].variants[vi].fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect();
                    if args.len() != ftys.len() {
                        self.arity_error(&format!("`{}`", name.name), ftys.len(), args.len(), span);
                        return ir::Expr::poison(span);
                    }
                    // The fields are worked out as they are written.
                    let mut slots: Vec<Option<ir::Expr>> = vec![None; ftys.len()];
                    let mut written = vec![];
                    for (i, a) in args.iter().enumerate() {
                        let idx = match &a.name {
                            Some(n) => match ftys.iter().position(|(fname, _)| *fname == n.name) {
                                Some(j) => j,
                                None => {
                                    self.err(Diagnostic::new("E0103", format!("`{}` has no field `{}`", name.name, n.name), n.span, "unknown field"));
                                    continue;
                                }
                            },
                            None => i,
                        };
                        let x = self.expr_as(&a.value, &ftys[idx].1);
                        let x = self.consume(x);
                        slots[idx] = Some(x);
                        written.push(idx);
                    }
                    let order = ir::order_of(&written, slots.len());
                    let vals = slots.into_iter().map(|s| s.unwrap_or_else(|| ir::Expr::poison(span))).collect();
                    return self.mk(K::Variant(eid, vi, vals, order), Ty::Enum(eid), span);
                }
                if let Some(&f) = self.enums[eid].methods.get(&name.name) {
                    let list = if name.name == "from" { self.from_functions(&Ty::Enum(eid)) } else { vec![] };
                    let f = if list.len() > 1 {
                        let tname = self.enums[eid].name.clone();
                        match self.pick_from(&list, &tname, &Ty::Enum(eid), args) {
                            Some(f) => f,
                            None => return ir::Expr::poison(span),
                        }
                    } else {
                        f
                    };
                    self.add_ref(Sym::Fn(f), name.span);
                    self.check_fn_visible(f, name.span, "used here");
                    let sub = self.enum_subst(eid);
                    return self.call_expr(f, args, span, None, sub);
                }
                return self.unknown_variant(eid, name);
            }
            Ty::Poison => return ir::Expr::poison(span),
            _ => {}
        }
        let _ = ty_span;
        let label = match (shown.split('<').next(), &name.name[..]) {
            (Some("List"), "from" | "of") => "a list is written with its items, as in `[1, 2]`, and another copied with `.copy()`",
            (Some("String"), "from") => "a `String` of a text is made with `.copy()`, as in `\"a\".copy()`",
            _ => "unknown function",
        };
        self.err(Diagnostic::new("E0103", format!("`{}` has no function `{}`", shown, name.name), name.span, label));
        ir::Expr::poison(span)
    }

    fn infer_error(&mut self, span: Span, what: &str) -> ir::Expr {
        self.err(Diagnostic::new(
            "E0107",
            format!("cannot tell the {} of this `{}`", if what == "Map" { "key and value types" } else { "element type" }, what),
            span,
            format!("write it out, as in `{}<{}>.new()`, or add a type annotation", what, if what == "Map" { "String, i64" } else { "i64" }),
        ));
        ir::Expr::poison(span)
    }

    fn method_call(&mut self, base: &ast::Expr, name: &ast::Ident, args: &[ast::Arg], span: Span, exp: Option<&Ty>, targs: Option<(&[ast::TypeExpr], Span)>) -> ir::Expr {
        // `Text("a").tooltip("b")`: a chain that starts with a bare member gives the type it is
        // expected to give at every call, so the member is looked up there.
        let chain = exp.map(literal_target).filter(|_| self.member_chain(base)).cloned();
        let recv = self.expr(base, chain.as_ref());
        if let Some(t) = chain {
            if recv.ty != t && !recv.ty.is_poison() {
                let (want, found) = (self.show(&t), self.show(&recv.ty));
                self.err(Diagnostic::new(
                    "E0101",
                    format!("expected `{}`, found `{}`", want, found),
                    base.span,
                    format!("a chain that starts with a bare member must give `{}` at every call, so that the member is found in `{}`", want, want),
                ));
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
        }
        if let Some((_, tspan)) = targs {
            if !recv.ty.is_poison() && !self.takes_type_args(&recv.ty, &name.name) {
                let shown = self.show(&recv.ty);
                let at = Span { lo: name.span.hi, hi: tspan.hi };
                let written = self.text(at).to_string();
                self.err(
                    Diagnostic::new("E0103", format!("`{}.{}` does not take type arguments", shown, name.name), at, "it has no type parameters")
                        .fix(format!("remove `{}`", written), vec![edit(at, "")]),
                );
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
        }
        // `.copy()` of a handle copies the shared object, not just the value behind it.
        if name.name == "copy" && args.is_empty() && matches!(recv.ty, Ty::Shared(..) | Ty::Weak(..)) {
            let inner = match &recv.ty {
                Ty::Shared(i, _) | Ty::Weak(i, _) => (**i).clone(),
                _ => unreachable!(),
            };
            if self.uncopyable(&inner) && matches!(recv.ty, Ty::Shared(..)) {
                let label = if self.contains_fn(&inner) { "a closure's captured values cannot be copied" } else { "`.copy()` of a handle copies the value it points at" };
                let d = self.no_copy_error(&recv.ty.clone(), name.span, label);
                self.err(d);
                return ir::Expr::poison(span);
            }
            let t = recv.ty.clone();
            return self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), t, span);
        }
        // `.copy()` of a box gives a new box holding a copy of the value.
        if name.name == "copy" && args.is_empty() && matches!(&recv.ty, Ty::Boxed(i) if !matches!(**i, Ty::Any(_))) {
            if self.contains_fn(&recv.ty) {
                let shown = self.show(&recv.ty);
                self.err(Diagnostic::new("E0138", format!("`{}` cannot be copied because it holds a closure or a task", shown), name.span, "a closure's captured values cannot be copied"));
                return ir::Expr::poison(span);
            }
            let t = recv.ty.clone();
            return self.mk(K::Builtin(Builtin::Copy, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), t, span);
        }
        let recv = self.auto_deref(recv);
        let rty = recv.ty.clone();
        self.index_dot(name, &rty);
        let m = name.name.as_str();
        if rty.is_poison() {
            for a in args {
                self.expr(&a.value, None);
            }
            return ir::Expr::poison(span);
        }
        if let Ty::Param(p) = &rty {
            return self.param_method_call(*p, recv, base, name, args, span);
        }
        // `x.get_unchecked(i)` and `x.get_unchecked(a..b)`: `x[i]` and `x[a..b]`, the same
        // place or view, which a release build does not check (section 14).
        if m == "get_unchecked" && matches!(rty, Ty::List(_) | Ty::Array(..) | Ty::Slice(_) | Ty::Str | Ty::String) {
            let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
            if !self.cur.unsafe_ok {
                let (open, close) = (Span { lo: base.span.hi, hi: a.value.span.lo }, Span { lo: a.value.span.hi, hi: span.hi });
                self.err(
                    Diagnostic::new("E0601", "`get_unchecked` needs `unsafe`", span, "put it inside an `unsafe { }` block, or in an `unsafe fn`")
                        .suggestion("index with `[ ]`, which every build checks", vec![edit(open, "["), edit(close, "]")]),
                );
            }
            let mut e = self.index_of(recv, base.span, &a.value, span);
            let mark = |i: &mut Box<ir::Expr>| {
                let s = i.span;
                let inner = std::mem::replace(&mut **i, ir::Expr::poison(s));
                let (ty, s) = (inner.ty.clone(), inner.span);
                **i = ir::Expr { kind: K::Coerce(Coerce::Unchecked, Box::new(inner)), ty, span: s };
            };
            match &mut e.kind {
                K::Index(_, i) | K::SliceRange(_, i, _, _) => mark(i),
                _ => {}
            }
            return e;
        }
        if let Ty::Iter(_) = &rty {
            let ret = match targs {
                Some((ta, tspan)) if ta.len() != 1 => {
                    self.err(Diagnostic::new("E0115", format!("`map` takes 1 type argument, found {}", ta.len()), tspan, "the type of the values it gives"));
                    return ir::Expr::poison(span);
                }
                Some((ta, _)) => Some(self.resolve_type(&ta[0])),
                None => None,
            };
            return self.iter_method(recv, name, args, span, ret);
        }
        if rty == Ty::Arena {
            match m {
                "release" => {
                    self.need_unsafe("`Arena.release`", span);
                    if !args.is_empty() {
                        self.arity_error("`release`", 0, args.len(), span);
                    }
                    if !self.mutable_receiver(&recv, base.span, m) {
                        return ir::Expr::poison(span);
                    }
                    self.check_mutable(&recv, base.span, Some("`release` frees its memory"));
                    return self.mk(K::Builtin(Builtin::ArenaRelease, vec![ir::Arg { expr: recv, mode: ParamMode::Mut }]), Ty::Void, span);
                }
                "alloc" => {
                    let Some((targs, _)) = targs else {
                        self.err(Diagnostic::new("E0115", "`alloc` needs the type written out", name.span, "as in `arena.alloc<i64>(count)`"));
                        return ir::Expr::poison(span);
                    };
                    self.need_unsafe("`Arena.alloc`", span);
                    if targs.len() != 1 {
                        self.err(Diagnostic::new("E0115", format!("`alloc` takes 1 type argument, found {}", targs.len()), name.span, "as in `arena.alloc<i64>(count)`"));
                        return ir::Expr::poison(span);
                    }
                    if !self.mutable_receiver(&recv, base.span, "alloc") {
                        return ir::Expr::poison(span);
                    }
                    self.check_mutable(&recv, base.span, Some("`alloc` takes memory from it"));
                    let t = self.pointee_type(&targs[0]);
                    let Some(a) = self.single_arg(args, "alloc", span) else { return ir::Expr::poison(span) };
                    let n = self.expr_as(&a.value, &I64);
                    return self.mk(K::Builtin(Builtin::ArenaAlloc, vec![ir::Arg { expr: recv, mode: ParamMode::Mut }, ir::Arg { expr: n, mode: ParamMode::Read }]), Ty::Ptr(Box::new(t)), span);
                }
                _ => {
                    self.err(Diagnostic::new("E0103", format!("an `Arena` has no method `{}`", m), name.span, "arenas have `alloc<T>(count)` and `release()`"));
                    return ir::Expr::poison(span);
                }
            }
        }
        // A method of the value a pointer points at.
        let (recv, rty) = if let Ty::Ptr(inner) = &rty {
            self.need_unsafe("calling a method through a pointer", span);
            let t = (**inner).clone();
            let s = recv.span;
            (self.mk(K::Deref(Box::new(recv)), t.clone(), s), t)
        } else {
            (recv, rty)
        };
        if let Ty::Task(_) = &rty {
            match m {
                "wait" => {
                    if !args.is_empty() {
                        self.arity_error("`wait`", 0, args.len(), span);
                    }
                    if self.cur.is_async {
                        self.err(Diagnostic::new("E0703", "`wait()` would stop every other task", span, "in an async function, write `await` instead"));
                        return ir::Expr::poison(span);
                    }
                    self.blocking_call("wait", span);
                    let Ty::Task(inner) = &rty else { unreachable!() };
                    let inner = (**inner).clone();
                    let r = self.consume(recv);
                    return self.mk(K::Builtin(Builtin::TaskWait, vec![ir::Arg { expr: r, mode: ParamMode::Own }]), inner, span);
                }
                "detach" => {
                    if !args.is_empty() {
                        self.arity_error("`detach`", 0, args.len(), span);
                    }
                    let r = self.consume(recv);
                    return self.mk(K::Builtin(Builtin::TaskDetach, vec![ir::Arg { expr: r, mode: ParamMode::Own }]), Ty::Void, span);
                }
                "cancel" | "is_done" => {
                    if !args.is_empty() {
                        self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                    }
                    if m == "cancel" {
                        let r = self.consume(recv);
                        return self.mk(K::Builtin(Builtin::TaskCancel, vec![ir::Arg { expr: r, mode: ParamMode::Own }]), Ty::Void, span);
                    }
                    return self.mk(K::Builtin(Builtin::TaskIsDone, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), Ty::Bool, span);
                }
                _ => {
                    self.err(Diagnostic::new("E0103", format!("a task has no method `{}`", m), name.span, "tasks have `cancel()`, `detach()`, `is_done()` and `wait()`; `await` gives the result"));
                    return ir::Expr::poison(span);
                }
            }
        }
        if let Ty::Mutex(inner) = &rty {
            let inner = (**inner).clone();
            if m != "lock" {
                self.err(Diagnostic::new("E0103", format!("a mutex has no method `{}`", m), name.span, "call `.lock()` to reach the value"));
                return ir::Expr::poison(span);
            }
            if !args.is_empty() {
                self.arity_error("`lock`", 0, args.len(), span);
            }
            if !is_place(&recv) {
                self.err(Diagnostic::new("E0712", "`lock()` needs a mutex held in a variable or field", recv.span, "store the mutex in a `const` first"));
                return ir::Expr::poison(span);
            }
            return self.mk(K::Builtin(Builtin::MutexLock, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), inner, span);
        }
        if let Ty::RwLock(inner) = &rty {
            let inner = (**inner).clone();
            let b = match m {
                "read" => Builtin::RwLockRead,
                "write" => Builtin::RwLockWrite,
                _ => {
                    self.err(Diagnostic::new("E0103", format!("a read-write lock has no method `{}`", m), name.span, "call `.read()` to read the value, or `.write()` to change it"));
                    return ir::Expr::poison(span);
                }
            };
            if !args.is_empty() {
                self.arity_error(&format!("`{}`", m), 0, args.len(), span);
            }
            if !is_place(&recv) {
                self.err(Diagnostic::new("E0712", format!("`{}()` needs a lock held in a variable or field", m), recv.span, "store the lock in a `const` first"));
                return ir::Expr::poison(span);
            }
            return self.mk(K::Builtin(b, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), inner, span);
        }
        if let Ty::Atomic(inner) = &rty {
            return self.atomic_method(recv, (**inner).clone(), m, name.span, args, span);
        }
        if let Ty::Channel(inner) = &rty {
            let inner = (**inner).clone();
            let want = match m {
                "send" | "receive_timeout" | "receive_timeout_blocking" => 1,
                "receive" | "receive_blocking" | "try_receive" | "close" | "is_closed" => 0,
                _ => {
                    self.err(Diagnostic::new(
                        "E0103",
                        format!("a channel has no method `{}`", m),
                        name.span,
                        "channels have `send`, `receive`, `receive_blocking`, `receive_timeout`, `receive_timeout_blocking`, `try_receive`, `close` and `is_closed`",
                    ));
                    return ir::Expr::poison(span);
                }
            };
            if args.len() != want {
                self.arity_error(&format!("`{}`", m), want, args.len(), span);
                return ir::Expr::poison(span);
            }
            let opt = Ty::Option(Box::new(inner.clone()));
            let mut out = vec![ir::Arg { expr: recv, mode: ParamMode::Read }];
            let (b, rt) = match m {
                "send" => {
                    self.no_named(&args[0]);
                    let v = self.expr_as(&args[0].value, &inner);
                    let v = self.consume(v);
                    out.push(ir::Arg { expr: v, mode: ParamMode::Own });
                    (Builtin::ChanSend, Ty::Void)
                }
                "receive" => {
                    if !self.cur.is_async {
                        if self.bad_await {
                            return ir::Expr::poison(span);
                        }
                        self.err(Diagnostic::new("E0704", "`receive` returns a task, so it can only be used in an async function", span, "use `receive_blocking` outside async code"));
                        return ir::Expr::poison(span);
                    }
                    (Builtin::ChanReceive, Ty::Task(Box::new(opt)))
                }
                "receive_blocking" => {
                    self.blocking_call("receive_blocking", span);
                    (Builtin::ChanReceiveBlocking, opt)
                }
                "receive_timeout" | "receive_timeout_blocking" => {
                    self.no_named(&args[0]);
                    let ms = self.expr_as(&args[0].value, &crate::types::I64);
                    out.push(ir::Arg { expr: ms, mode: ParamMode::Read });
                    let res = Ty::Result(Box::new(opt), Box::new(Ty::Error));
                    if m == "receive_timeout_blocking" {
                        self.blocking_call("receive_timeout_blocking", span);
                        (Builtin::ChanReceiveTimeoutBlocking, res)
                    } else {
                        if !self.cur.is_async {
                            if self.bad_await {
                                return ir::Expr::poison(span);
                            }
                            self.err(Diagnostic::new("E0704", "`receive_timeout` returns a task, so it can only be used in an async function", span, "use `receive_timeout_blocking` outside async code"));
                            return ir::Expr::poison(span);
                        }
                        (Builtin::ChanReceiveTimeout, Ty::Task(Box::new(res)))
                    }
                }
                "try_receive" => (Builtin::ChanTryReceive, opt),
                "is_closed" => (Builtin::ChanIsClosed, Ty::Bool),
                _ => (Builtin::ChanClose, Ty::Void),
            };
            return self.mk(K::Builtin(b, out), rt, span);
        }
        if let Ty::Weak(t, mutable) = &rty {
            if m == "get" {
                if !args.is_empty() {
                    self.arity_error("`get`", 0, args.len(), span);
                }
                let rt = Ty::Option(Box::new(Ty::Shared(t.clone(), *mutable)));
                return self.mk(K::Builtin(Builtin::WeakGet, vec![ir::Arg { expr: recv, mode: ParamMode::Read }]), rt, span);
            }
            if m != "copy" {
                self.err(Diagnostic::new("E0103", format!("a `weak` handle has no method `{}`", m), name.span, "call `.get()` to reach the object, if it is still alive"));
                return ir::Expr::poison(span);
            }
        }
        if let Ty::Boxed(inner) = &rty {
            if let Ty::Any(i) = **inner {
                return self.dyn_method_call(i, recv, base, name, args, span);
            }
        }
        // User methods.
        let user = match &rty {
            Ty::Struct(sid) => self.structs[*sid].methods.get(m).copied(),
            Ty::Enum(eid) => self.enums[*eid].methods.get(m).copied(),
            _ => None,
        };
        if let Some(f) = user {
            self.add_ref(Sym::Fn(f), name.span);
            self.check_fn_visible(f, name.span, "used here");
            let first = self.fns[f].params.first();
            let Some(selfp) = first.filter(|p| p.is_self) else {
                let tn = self.show(&rty);
                self.err(Diagnostic::new("E0109", format!("`{}` does not take `self`", m), name.span, format!("call it as `{}.{}(...)`", tn, m)));
                return ir::Expr::poison(span);
            };
            let mode = selfp.mode;
            let r = match mode {
                ParamMode::Read => recv,
                ParamMode::Mut => {
                    if !is_place(&recv) {
                        self.err(Diagnostic::new("E0205", format!("`{}` modifies its receiver, which must be a variable", m), base.span, "this is a temporary value"));
                        return ir::Expr::poison(span);
                    }
                    self.check_mutable(&recv, base.span, Some(&format!("`{}` modifies it here", m)));
                    recv
                }
                ParamMode::Own => self.consume(recv),
            };
            let mut sub = match &rty {
                Ty::Struct(sid) => self.struct_subst(*sid),
                Ty::Enum(eid) => self.enum_subst(*eid),
                _ => HashMap::new(),
            };
            if let Some((ta, tspan)) = targs {
                let own = self.own_tparams(f);
                if own.len() != ta.len() {
                    self.err(Diagnostic::new(
                        "E0115",
                        format!("`{}` takes {} type argument{}, found {}", m, own.len(), if own.len() == 1 { "" } else { "s" }, ta.len()),
                        tspan,
                        "wrong number of type arguments",
                    ));
                    return ir::Expr::poison(span);
                }
                for (p, t) in own.iter().zip(ta) {
                    let ty = self.resolve_type(t);
                    sub.insert(*p, ty);
                }
            }
            return self.call_expr(f, args, span, Some(ir::Arg { expr: r, mode }), sub);
        }
        // `x.f(args)` with no method `f` calls the field `f` when it holds a function
        // (SPEC.md section 9.1). Calling a `fn` value changes nothing, so `x` may be read-only.
        if let Ty::Struct(sid) = &rty {
            let sid = *sid;
            if let Some(fi) = self.structs[sid].fields.iter().position(|f| f.name == m).filter(|_| m != "copy") {
                let ft = self.structs[sid].fields[fi].ty.clone();
                let callable = |t: &Ty| matches!(t, Ty::Fn(..) | Ty::CFn(..));
                if callable(&ft) || matches!(&ft, Ty::Shared(t, _) | Ty::Boxed(t) if callable(t)) {
                    self.add_ref(Sym::Field(sid, fi), name.span);
                    self.check_field_visible(sid, fi, name.span);
                    let callee = self.mk(K::Field(Box::new(recv), fi), ft, Span { lo: base.span.lo, hi: name.span.hi });
                    self.placeholder = Some(callee);
                    let hole = ast::Expr { kind: ast::ExprKind::Placeholder, span: Span { lo: base.span.lo, hi: name.span.hi } };
                    return self.call_value(&hole, args, span);
                }
                let (shown, ftn) = (self.show(&rty), self.show(&ft));
                self.err(Diagnostic::new("E0103", format!("`{}` has no method `{}`", shown, m), name.span, format!("`{}` is a field of type `{}`, which is not a function", m, ftn)));
                for a in args {
                    self.expr(&a.value, None);
                }
                return ir::Expr::poison(span);
            }
        }
        let read = |e: ir::Expr| ir::Arg { expr: e, mode: ParamMode::Read };
        // `.copy()` exists on every type.
        if m == "copy" {
            if !args.is_empty() {
                self.arity_error("`copy`", 0, args.len(), span);
            }
            if self.uncopyable(&rty) {
                let label = if self.contains_fn(&rty) { "a closure's captured values cannot be copied" } else { "it is moved, never copied; to use it from several places, put it behind `shared`" };
                let d = self.no_copy_error(&rty, name.span, label);
                self.err(d);
                return ir::Expr::poison(span);
            }
            let t = match &rty {
                Ty::Str => Ty::String,
                Ty::Slice(e) => Ty::List(e.clone()),
                other => other.clone(),
            };
            return self.mk(K::Builtin(Builtin::Copy, vec![read(recv)]), t, span);
        }
        let text_like = matches!(rty, Ty::Str | Ty::String);
        if text_like {
            let as_str = |c: &mut Self, r: ir::Expr| c.coerce(r, &Ty::Str);
            let simple: Option<(Builtin, Option<Ty>, Ty)> = match m {
                "is_empty" => Some((Builtin::StrIsEmpty, None, Ty::Bool)),
                "starts_with" => Some((Builtin::StrStartsWith, Some(Ty::Str), Ty::Bool)),
                "ends_with" => Some((Builtin::StrEndsWith, Some(Ty::Str), Ty::Bool)),
                "contains" => Some((Builtin::StrContains, Some(Ty::Str), Ty::Bool)),
                "contains_char" => Some((Builtin::StrContainsChar, Some(Ty::Char), Ty::Bool)),
                "find" => Some((Builtin::StrFind, Some(Ty::Str), Ty::Option(Box::new(I64)))),
                "rfind" => Some((Builtin::StrRfind, Some(Ty::Str), Ty::Option(Box::new(I64)))),
                "trim" => Some((Builtin::StrTrim, None, Ty::Str)),
                "strip_prefix" => Some((Builtin::StrStripPrefix, Some(Ty::Str), Ty::Option(Box::new(Ty::Str)))),
                "strip_suffix" => Some((Builtin::StrStripSuffix, Some(Ty::Str), Ty::Option(Box::new(Ty::Str)))),
                "split_once" => Some((Builtin::StrSplitOnce, Some(Ty::Str), Ty::Option(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str]))))),
                "take_chars" => Some((Builtin::StrTakeChars, Some(I64), Ty::Str)),
                "shorten" => Some((Builtin::StrShorten, Some(I64), Ty::String)),
                "is_char_boundary" => Some((Builtin::StrIsCharBoundary, Some(I64), Ty::Bool)),
                "floor_char_boundary" => Some((Builtin::StrFloorCharBoundary, Some(I64), I64)),
                "ceil_char_boundary" => Some((Builtin::StrCeilCharBoundary, Some(I64), I64)),
                "to_upper" => Some((Builtin::StrToUpper, None, Ty::String)),
                "repeat" => Some((Builtin::StrRepeat, Some(I64), Ty::String)),
                "to_c" => Some((Builtin::ToC, None, Ty::CString)),
                "to_lower" => Some((Builtin::StrToLower, None, Ty::String)),
                _ => None,
            };
            if m == "replace" {
                if args.len() != 2 {
                    self.arity_error("`replace`", 2, args.len(), span);
                    return ir::Expr::poison(span);
                }
                let r = as_str(self, recv);
                let mut out = vec![read(r)];
                for a in args {
                    self.no_named(a);
                    let x = self.expr_as(&a.value, &Ty::Str);
                    out.push(read(x));
                }
                return self.mk(K::Builtin(Builtin::StrReplace, out), Ty::String, span);
            }
            if let Some((b, arg, rt)) = simple {
                let r = as_str(self, recv);
                let mut out = vec![read(r)];
                match arg {
                    Some(at) => {
                        let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                        let x = self.expr_as(&a.value, &at);
                        out.push(read(x));
                    }
                    None => {
                        if !args.is_empty() {
                            self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                        }
                    }
                }
                return self.mk(K::Builtin(b, out), rt, span);
            }
            if rty == Ty::String {
                let mutating: Option<(Builtin, Option<Ty>)> = match m {
                    "push" => Some((Builtin::StringPush, Some(Ty::Str))),
                    "push_char" => Some((Builtin::StringPushChar, Some(Ty::Char))),
                    "clear" => Some((Builtin::StringClear, None)),
                    _ => None,
                };
                if let Some((b, arg)) = mutating {
                    if !self.mutable_receiver(&recv, base.span, m) {
                        return ir::Expr::poison(span);
                    }
                    let mut out = vec![ir::Arg { expr: recv, mode: ParamMode::Mut }];
                    if let Some(at) = arg {
                        let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                        let x = self.expr_as(&a.value, &at);
                        out.push(read(x));
                    } else if !args.is_empty() {
                        self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                    }
                    return self.mk(K::Builtin(b, out), Ty::Void, span);
                }
            }
            if matches!(m, "split" | "lines" | "chars" | "bytes") {
                let r = as_str(self, recv);
                let (source, elem) = match m {
                    "split" => {
                        let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                        let sep = self.expr_as(&a.value, &Ty::Str);
                        (ir::IterSource::Split(Box::new(sep)), Ty::Str)
                    }
                    _ => {
                        if !args.is_empty() {
                            self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                        }
                        match m {
                            "lines" => (ir::IterSource::Lines, Ty::Str),
                            "chars" => (ir::IterSource::Chars, Ty::Char),
                            _ => (ir::IterSource::Bytes, Ty::Int(IntKind::U8)),
                        }
                    }
                };
                let l = ir::IterLoop { source, seq: r, stages: vec![], sink: None, param: None, body: None };
                return self.mk(K::Iter(Box::new(l)), Ty::Iter(Box::new(elem)), span);
            }
        }
        if m == "join" {
            if let Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) = &rty {
                if matches!(**e, Ty::Str | Ty::String) {
                    let st = Ty::Slice(e.clone());
                    let r = self.coerce(recv, &st);
                    let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                    let x = self.expr_as(&a.value, &Ty::Str);
                    return self.mk(K::Builtin(Builtin::StrJoin, vec![read(r), read(x)]), Ty::String, span);
                }
            }
        }
        match &rty {
            // A fixed array can be reordered in place like a list; it cannot grow or shrink.
            Ty::List(elem) | Ty::Array(elem, _) if matches!(rty, Ty::List(_)) || matches!(m, "sort" | "sort_by" | "reverse" | "swap") => {
                let elem = (**elem).clone();
                if m == "extend" {
                    if !self.mutable_receiver(&recv, base.span, m) {
                        return ir::Expr::poison(span);
                    }
                    if self.uncopyable(&elem) {
                        let d = self.no_copy_error(&elem, name.span, "`extend` copies the elements");
                        self.err(d);
                        return ir::Expr::poison(span);
                    }
                    let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                    let x = self.expr_as(&a.value, &Ty::Slice(Box::new(elem.clone())));
                    return self.mk(K::Builtin(Builtin::ListExtend, vec![ir::Arg { expr: recv, mode: ParamMode::Mut }, read(x)]), Ty::Void, span);
                }
                let spec: Option<(Builtin, Vec<(Ty, ParamMode)>, Ty, bool)> = match m {
                    "push" => Some((Builtin::ListPush, vec![(elem.clone(), ParamMode::Own)], Ty::Void, true)),
                    "pop" => Some((Builtin::ListPop, vec![], Ty::Option(Box::new(elem.clone())), true)),
                    "clear" => Some((Builtin::ListClear, vec![], Ty::Void, true)),
                    "truncate" => Some((Builtin::ListTruncate, vec![(I64, ParamMode::Read)], Ty::Void, true)),
                    "reverse" => Some((Builtin::ListReverse, vec![], Ty::Void, true)),
                    "swap" => Some((Builtin::ListSwap, vec![(I64, ParamMode::Read), (I64, ParamMode::Read)], Ty::Void, true)),
                    "insert" => Some((Builtin::ListInsert, vec![(I64, ParamMode::Read), (elem.clone(), ParamMode::Own)], Ty::Void, true)),
                    "remove" => Some((Builtin::ListRemove, vec![(I64, ParamMode::Read)], elem.clone(), true)),
                    "sort" => Some((Builtin::ListSort, vec![], Ty::Void, true)),
                    "first" => Some((Builtin::ListFirst, vec![], Ty::Option(Box::new(elem.clone())), false)),
                    "last" => Some((Builtin::ListLast, vec![], Ty::Option(Box::new(elem.clone())), false)),
                    "contains" => Some((Builtin::ListContains, vec![(Self::lookup_ty(&elem), ParamMode::Read)], Ty::Bool, false)),
                    "index_of" => Some((Builtin::ListIndexOf, vec![(Self::lookup_ty(&elem), ParamMode::Read)], Ty::Option(Box::new(I64)), false)),
                    "sort_by" => Some((Builtin::ListSortBy, vec![(Ty::Fn(vec![elem.clone(), elem.clone()], Box::new(Ty::Bool), Modes::READ), ParamMode::Read)], Ty::Void, true)),
                    "retain" => Some((Builtin::ListRetain, vec![(Ty::Fn(vec![elem.clone()], Box::new(Ty::Bool), Modes::READ), ParamMode::Read)], Ty::Void, true)),
                    _ => None,
                };
                if let Some((b, params, rt, mutating)) = spec {
                    if b == Builtin::ListSort && !self.orderable(&elem) {
                        let shown = self.show(&elem);
                        self.err(Diagnostic::new("E0104", format!("`{}` values cannot be ordered", shown), name.span, "`sort` needs values that support `<`"));
                        return ir::Expr::poison(span);
                    }
                    if matches!(b, Builtin::ListContains | Builtin::ListIndexOf) && !self.comparable(&elem) {
                        let shown = self.show(&elem);
                        self.err(Diagnostic::new("E0104", format!("`{}` values cannot be compared", shown), name.span, format!("`{}` needs `==`", m)));
                        return ir::Expr::poison(span);
                    }
                    if mutating && !self.mutable_receiver(&recv, base.span, m) {
                        return ir::Expr::poison(span);
                    }
                    if args.len() != params.len() {
                        self.arity_error(&format!("`{}`", m), params.len(), args.len(), span);
                        return ir::Expr::poison(span);
                    }
                    let mut out = vec![ir::Arg { expr: recv, mode: if mutating { ParamMode::Mut } else { ParamMode::Read } }];
                    for (a, (pt, pm)) in args.iter().zip(params) {
                        self.no_named(a);
                        // A closure given to keep (`fns.push(() => ...)`) is owned.
                        if pm == ParamMode::Read && matches!(pt, Ty::Fn(..)) && matches!(a.value.kind, ast::ExprKind::Closure { .. }) {
                            self.borrow_closure = true;
                        }
                        let x = self.expr_as(&a.value, &pt);
                        self.borrow_closure = false;
                        let x = if pm == ParamMode::Own { self.consume(x) } else { x };
                        out.push(ir::Arg { expr: x, mode: pm });
                    }
                    return self.mk(K::Builtin(b, out), rt, span);
                }
            }
            Ty::Map(..) | Ty::Set(_) => {
                return self.collection_method(recv, &rty, base, name, args, span);
            }
            Ty::Slice(elem) | Ty::Array(elem, _) if m == "first" || m == "last" => {
                if !args.is_empty() {
                    self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                }
                let elem = (**elem).clone();
                let r = if let Ty::Array(..) = rty { self.coerce(recv, &Ty::Slice(Box::new(elem.clone()))) } else { recv };
                let b = if m == "first" { Builtin::ListFirst } else { Builtin::ListLast };
                return self.mk(K::Builtin(b, vec![read(r)]), Ty::Option(Box::new(elem)), span);
            }
            Ty::Slice(elem) | Ty::Array(elem, _) if m == "contains" || m == "index_of" => {
                let elem = (**elem).clone();
                let Some(a) = self.single_arg(args, m, span) else { return ir::Expr::poison(span) };
                let r = if let Ty::Array(..) = rty { self.coerce(recv, &Ty::Slice(Box::new(elem.clone()))) } else { recv };
                let x = self.expr_as(&a.value, &Self::lookup_ty(&elem));
                if m == "index_of" {
                    return self.mk(K::Builtin(Builtin::ListIndexOf, vec![read(r), read(x)]), Ty::Option(Box::new(I64)), span);
                }
                return self.mk(K::Builtin(Builtin::ListContains, vec![read(r), read(x)]), Ty::Bool, span);
            }
            // `r.ok()` and `r.err()`: one side of a `Result` as an optional (a copy).
            Ty::Result(a, b) if (m == "ok" || m == "err") && args.is_empty() => {
                let inner = if m == "ok" { (**a).clone() } else { (**b).clone() };
                if inner == Ty::Void {
                    self.err(Diagnostic::new("E0103", "a `Result<void>` has no value to take", name.span, "use `is_ok()`"));
                    return ir::Expr::poison(span);
                }
                if self.uncopyable(&inner) && !self.contains_fn(&inner) {
                    let d = self.no_copy_error(&inner, name.span, format!("`{}()` gives a copy; `match` on the result instead", m));
                    self.err(d);
                    return ir::Expr::poison(span);
                }
                self.push_scope();
                let kind = if self.is_owned(&inner) { LocalKind::View } else { LocalKind::Owning };
                let id = self.hidden_local("part", inner.clone(), kind, false, span);
                let srcs = self.view_sources(&recv);
                self.cur.locals[id].sources = srcs;
                self.pop_scope();
                let x = self.mk(K::Local(id), inner.clone(), span);
                let x = if self.is_owned(&inner) { self.mk(K::Builtin(Builtin::Copy, vec![read(x)]), inner.clone(), span) } else { x };
                let ot = Ty::Option(Box::new(inner));
                let some = self.coerce(x, &ot);
                let pat = if m == "ok" { ir::Pat::Ok(Box::new(ir::Pat::Bind(id))) } else { ir::Pat::Err(Box::new(ir::Pat::Bind(id))) };
                let none = self.mk(K::NoneLit, ot.clone(), span);
                let mt = ir::Match {
                    scrut: recv,
                    arms: vec![ir::Arm { pats: vec![pat], guard: None, body: ir::ArmBody::Expr(some) }, ir::Arm { pats: vec![ir::Pat::Wild], guard: None, body: ir::ArmBody::Expr(none) }],
                    ty: ot.clone(),
                    by_ref: false,
                    chain: true,
                };
                return self.mk(K::Match(Box::new(mt)), ot, span);
            }
            Ty::Result(_, _) if m == "is_ok" || m == "is_error" => {
                if !args.is_empty() {
                    self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                }
                let b = if m == "is_ok" { Builtin::IsOk } else { Builtin::IsError };
                return self.mk(K::Builtin(b, vec![read(recv)]), Ty::Bool, span);
            }
            Ty::Option(_) if m == "is_some" || m == "is_none" => {
                if !args.is_empty() {
                    self.arity_error(&format!("`{}`", m), 0, args.len(), span);
                }
                let b = if m == "is_some" { Builtin::IsSome } else { Builtin::IsNone };
                return self.mk(K::Builtin(b, vec![read(recv)]), Ty::Bool, span);
            }
            _ => {}
        }
        if m == "iter" {
            let elem = match &rty {
                Ty::List(e) | Ty::Slice(e) | Ty::Array(e, _) => (**e).clone(),
                _ => {
                    let shown = self.show(&rty);
                    self.err(Diagnostic::new("E0103", format!("`{}` has no method `iter`", shown), name.span, "`iter` works on lists, arrays and slices"));
                    return ir::Expr::poison(span);
                }
            };
            if !args.is_empty() {
                self.arity_error("`iter`", 0, args.len(), span);
            }
            let l = ir::IterLoop { source: ir::IterSource::Seq, seq: recv, stages: vec![], sink: None, param: None, body: None };
            return self.mk(K::Iter(Box::new(l)), Ty::Iter(Box::new(elem)), span);
        }
        let shown = self.show(&rty);
        let d = Diagnostic::new("E0103", format!("`{}` has no method `{}`", shown, m), name.span, "unknown method");
        let d = self.say_meant(d, &rty, base.span, name, Some((span, args.len())), false);
        self.err(d);
        self.args_of_unknown(args);
        ir::Expr::poison(span)
    }

    fn collection_method(&mut self, recv: ir::Expr, rty: &Ty, base: &ast::Expr, name: &ast::Ident, args: &[ast::Arg], span: Span) -> ir::Expr {
        let m = name.name.as_str();
        let (k, v) = match rty {
            Ty::Map(k, v) => ((**k).clone(), Some((**v).clone())),
            Ty::Set(e) => ((**e).clone(), None),
            _ => unreachable!(),
        };
        let is_map = v.is_some();
        let lk = Self::lookup_ty(&k);
        let read = |e: ir::Expr| ir::Arg { expr: e, mode: ParamMode::Read };
        // Iterators.
        let source = match (m, is_map) {
            ("keys", true) => Some((ir::IterSource::MapKeys, k.clone())),
            ("values", true) => Some((ir::IterSource::MapValues, v.clone().unwrap())),
            ("entries", true) => Some((ir::IterSource::MapEntries, Ty::Tuple(vec![k.clone(), v.clone().unwrap()]))),
            ("iter", false) => Some((ir::IterSource::SetItems, k.clone())),
            _ => None,
        };
        if let Some((source, elem)) = source {
            if !args.is_empty() {
                self.arity_error(&format!("`{}`", m), 0, args.len(), span);
            }
            let l = ir::IterLoop { source, seq: recv, stages: vec![], sink: None, param: None, body: None };
            return self.mk(K::Iter(Box::new(l)), Ty::Iter(Box::new(elem)), span);
        }
        // (builtin, argument types and modes, result, modifies the receiver)
        let spec: Option<(Builtin, Vec<(Ty, ParamMode)>, Ty, bool)> = match (m, is_map) {
            ("get", true) => Some((Builtin::MapGet, vec![(lk.clone(), ParamMode::Read)], Ty::Option(Box::new(v.clone().unwrap())), false)),
            ("get_or_insert", true) => Some((Builtin::MapSlot, vec![(lk.clone(), ParamMode::Read), (v.clone().unwrap(), ParamMode::Own)], v.clone().unwrap(), true)),
            ("remove", true) => Some((Builtin::MapRemove, vec![(lk.clone(), ParamMode::Read)], Ty::Option(Box::new(v.clone().unwrap())), true)),
            ("contains", _) => Some((Builtin::MapContains, vec![(lk.clone(), ParamMode::Read)], Ty::Bool, false)),
            ("clear", _) => Some((Builtin::MapClear, vec![], Ty::Void, true)),
            ("insert", false) => Some((Builtin::SetInsert, vec![(k.clone(), ParamMode::Own)], Ty::Bool, true)),
            ("remove", false) => Some((Builtin::SetRemove, vec![(lk.clone(), ParamMode::Read)], Ty::Bool, true)),
            _ => None,
        };
        let Some((b, params, rt, mutating)) = spec else {
            let shown = self.show(rty);
            let have = if is_map {
                "maps have `get`, `get_or_insert`, `remove`, `contains`, `clear`, `keys`, `values`, `entries` and `len`; `map[key] = value` inserts"
            } else {
                "sets have `insert`, `contains`, `remove`, `clear`, `iter` and `len`"
            };
            let d = Diagnostic::new("E0103", format!("`{}` has no method `{}`", shown, m), name.span, have);
            let d = self.say_meant(d, rty, base.span, name, Some((span, args.len())), true);
            self.err(d);
            self.args_of_unknown(args);
            return ir::Expr::poison(span);
        };
        if mutating && !self.mutable_receiver(&recv, base.span, m) {
            return ir::Expr::poison(span);
        }
        if args.len() != params.len() {
            self.arity_error(&format!("`{}`", m), params.len(), args.len(), span);
            return ir::Expr::poison(span);
        }
        let mut out = vec![ir::Arg { expr: recv, mode: if mutating { ParamMode::Mut } else { ParamMode::Read } }];
        for (a, (pt, pm)) in args.iter().zip(params) {
            self.no_named(a);
            let x = self.expr_as(&a.value, &pt);
            let x = if pm == ParamMode::Own { self.consume(x) } else { x };
            out.push(ir::Arg { expr: x, mode: pm });
        }
        let _ = read;
        self.mk(K::Builtin(b, out), rt, span)
    }

    fn mutable_receiver(&mut self, recv: &ir::Expr, span: Span, m: &str) -> bool {
        if !is_place(recv) {
            self.err(Diagnostic::new("E0205", format!("`{}` modifies its receiver, which must be a variable", m), span, "this is a temporary value"));
            return false;
        }
        self.check_mutable(recv, span, Some(&format!("`{}` modifies it here", m)))
    }
}

// ---------- helpers ----------

/// The field types of the structs and enums one size needs (`Checker::structs_sizes`); the
/// others have none.
#[derive(Default)]
struct SomeLayouts {
    structs: HashMap<usize, Vec<Ty>>,
    enums: HashMap<usize, Vec<Vec<Ty>>>,
}

impl crate::codegen::FieldTypes for SomeLayouts {
    fn struct_fields(&self, id: usize) -> &[Ty] {
        self.structs.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }
    fn enum_variants(&self, id: usize) -> &[Vec<Ty>] {
        self.enums.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

/// `first` if no local of the function has that C name yet, otherwise `base` followed by the
/// first number from 2 that gives a new one. The numbers tried are remembered: trying them
/// all again made a function with many locals of the same name quadratic.
fn unique_c_name(c: &mut Ctx, first: String, base: &str) -> String {
    let mut c_name = first;
    if c.c_names.contains(&c_name) {
        let next = c.c_name_next.entry(base.to_string()).or_insert(2);
        loop {
            c_name = format!("{}{}", base, next);
            *next += 1;
            if !c.c_names.contains(&c_name) {
                break;
            }
        }
    }
    c.c_names.insert(c_name.clone());
    c_name
}

/// The visible local of that name: of the innermost scope that has one, the last declared.
fn lookup_in(c: &Ctx, name: &str) -> Option<usize> {
    // Within a scope, locals come in the order of their numbers.
    c.by_name.get(name)?.iter().max().map(|&(_, id)| id)
}

fn unsupported(what: &str, span: Span) -> Diagnostic {
    Diagnostic::new("E0900", format!("this compiler does not support {} yet", what), span, "not supported yet")
}

fn join_and(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        _ => format!("{} and {}", items[..items.len() - 1].join(", "), items[items.len() - 1]),
    }
}

fn join_or(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        _ => format!("{} or {}", items[..items.len() - 1].join(", "), items[items.len() - 1]),
    }
}

/// Whether values of the number type `a` hold more than those of `b`: a fraction, or more bits.
fn holds_more(a: &Ty, b: &Ty) -> bool {
    let size = |t: &Ty| match t {
        Ty::F64 => (1, 64),
        Ty::F32 => (1, 32),
        Ty::Int(k) => (0, k.bits()),
        _ => (0, 0),
    };
    size(a) > size(b)
}

fn closest(name: &str, candidates: &[(String, Option<Span>)]) -> Option<(String, Option<Span>)> {
    // One letter for another in a name of one or two says nothing about which was meant.
    if name.chars().count() < 3 {
        return candidates.iter().find(|c| c.0 != name && c.0.eq_ignore_ascii_case(name)).cloned();
    }
    let limit = (name.chars().count() / 3).max(1);
    let mut best: Option<(usize, &(String, Option<Span>))> = None;
    for c in candidates {
        if c.0 == name {
            continue;
        }
        let d = edit_distance(name, &c.0);
        if d <= limit && best.map(|(bd, _)| d < bd).unwrap_or(true) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c.clone())
}

fn fallback_literal(t: &Ty) -> Option<&'static str> {
    match t {
        Ty::Int(_) => Some("0"),
        Ty::F32 | Ty::F64 => Some("0.0"),
        Ty::Bool => Some("false"),
        Ty::Str | Ty::String => Some("\"\""),
        _ => None,
    }
}

/// The innermost `x?` that a chain of fields, calls and indexing starts from, as in `a?.b.c()`.
fn chain_try(e: &ast::Expr) -> Option<&ast::Expr> {
    let base = match &e.kind {
        ast::ExprKind::Field(b, _) | ast::ExprKind::Index(b, _) | ast::ExprKind::TupleField(b, _, _) => b,
        ast::ExprKind::Call { callee, .. } => match &callee.kind {
            ast::ExprKind::Field(b, _) => b,
            _ => return None,
        },
        _ => return None,
    };
    if let ast::ExprKind::Try(inner) = &base.kind {
        return chain_try_inner(inner).or(Some(base));
    }
    chain_try(base)
}

fn chain_try_inner(e: &ast::Expr) -> Option<&ast::Expr> {
    match &e.kind {
        ast::ExprKind::Try(inner) => chain_try_inner(inner).or(Some(e)),
        _ => chain_try(e),
    }
}

/// `e` with the node at `span` (in its chain) replaced by `with`.
fn replace_node(e: &ast::Expr, span: Span, with: ast::Expr) -> ast::Expr {
    if e.span == span && matches!(e.kind, ast::ExprKind::Try(_)) {
        return with;
    }
    let kind = match &e.kind {
        ast::ExprKind::Field(b, n) => ast::ExprKind::Field(Box::new(replace_node(b, span, with)), n.clone()),
        ast::ExprKind::Index(b, i) => ast::ExprKind::Index(Box::new(replace_node(b, span, with)), i.clone()),
        ast::ExprKind::TupleField(b, n, s) => ast::ExprKind::TupleField(Box::new(replace_node(b, span, with)), *n, *s),
        ast::ExprKind::Try(b) => ast::ExprKind::Try(Box::new(replace_node(b, span, with))),
        ast::ExprKind::Call { callee, args } => ast::ExprKind::Call { callee: Box::new(replace_node(callee, span, with)), args: args.clone() },
        other => other.clone(),
    };
    ast::Expr { kind, span: e.span }
}

fn pattern_mut_binds(p: &ast::Pattern) -> bool {
    match p {
        ast::Pattern::MutBind(_) => true,
        ast::Pattern::Variant { args: Some(a), .. } | ast::Pattern::Tuple(a, _) => a.iter().any(pattern_mut_binds),
        _ => false,
    }
}

fn pattern_binds(p: &ast::Pattern) -> bool {
    match p {
        ast::Pattern::Bind(_) | ast::Pattern::MutBind(_) => true,
        ast::Pattern::Variant { args: Some(a), .. } | ast::Pattern::Tuple(a, _) => a.iter().any(pattern_binds),
        _ => false,
    }
}

/// Why a value cannot be copied.
enum NoCopy {
    /// It holds a closure or a task.
    Fn,
    /// It holds a value of this type, which has `drop` and no `copy`.
    Drop(String),
}

fn is_plain_copy(t: &Ty, c: &Checker) -> bool {
    !c.is_owned(t) && !is_view_type(t)
}


pub fn is_place(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Local(_) => true,
        K::Builtin(Builtin::MapSlot, args) => is_place(&args[0].expr),
        K::Deref(_) => true,
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) => is_place(b),
        // Whatever a handle points at can be named, whether the handle is a variable or not.
        K::Coerce(Coerce::SharedDeref, _) | K::Builtin(Builtin::MutexLock | Builtin::RwLockRead | Builtin::RwLockWrite, _) => true,
        K::Index(b, _) => is_place(b) || matches!(b.ty, Ty::Slice(_) | Ty::Ptr(_)),
        _ => false,
    }
}

/// A place that `mut name = ...` can point at for as long as the name is used: one kept in
/// a variable, not a temporary or a locked value.
pub fn nameable_place(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Local(_) | K::Deref(_) => true,
        K::Builtin(Builtin::MapSlot, args) => nameable_place(&args[0].expr),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref | Coerce::SharedDeref, b) | K::Unwrap(b) => nameable_place(b),
        K::Index(b, _) => matches!(b.ty, Ty::Ptr(_)) || (!matches!(b.ty, Ty::Slice(_)) && nameable_place(b)),
        _ => false,
    }
}

/// Whether a place is memory reached through a raw pointer.
pub fn through_pointer(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Deref(_) => true,
        K::Index(b, _) => matches!(b.ty, Ty::Ptr(_)) || through_pointer(b),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Unwrap(b) | K::Coerce(Coerce::BoxDeref, b) => through_pointer(b),
        _ => false,
    }
}

pub fn place_root(e: &ir::Expr) -> Option<usize> {
    match &e.kind {
        K::Local(id) => Some(*id),
        K::Builtin(Builtin::MapSlot, args) => place_root(&args[0].expr),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) | K::Index(b, _) => place_root(b),
        K::Coerce(_, b) => place_root(b),
        _ => None,
    }
}

/// The fields a place goes through from its root, as far as they tell places apart: fields
/// of structs and tuples, and boxes and optionals, which their owner holds alone. An index or
/// a map entry ends the path, since elements are not told apart; a `shared` handle empties it,
/// since two fields may hold handles to one object.
fn place_fields(e: &ir::Expr) -> Vec<(bool, usize)> {
    fn walk(e: &ir::Expr, out: &mut Vec<(bool, usize)>, open: &mut bool) {
        match &e.kind {
            K::Field(b, f) => {
                walk(b, out, open);
                if *open {
                    out.push((false, *f));
                }
            }
            K::TupleField(b, f) => {
                walk(b, out, open);
                if *open {
                    out.push((true, *f));
                }
            }
            K::Local(_) => {}
            K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) => walk(b, out, open),
            K::Index(b, _) | K::ErrorMessage(b) => {
                walk(b, out, open);
                *open = false;
            }
            K::Builtin(Builtin::MapSlot, args) => {
                walk(&args[0].expr, out, open);
                *open = false;
            }
            K::Coerce(Coerce::SharedDeref, _) => {
                out.clear();
                *open = false;
            }
            K::Coerce(_, b) => {
                walk(b, out, open);
                *open = false;
            }
            _ => *open = false,
        }
    }
    let mut out = vec![];
    let mut open = true;
    walk(e, &mut out, &mut open);
    out
}

/// Whether two places of one root are apart: their fields differ before either path ends.
fn fields_disjoint(a: &[(bool, usize)], b: &[(bool, usize)]) -> bool {
    a.iter().zip(b.iter()).any(|(x, y)| x != y)
}

/// Whether a place reaches its data through a view (a slice), which cannot be modified.
/// Whether a place reaches its data through a `shared` handle, and if so whether it is `shared mut`.
/// A handle copied from a variable that is never mentioned again is moved instead, so the
/// count does not change (SPEC.md section 10.5).
fn last_use_moves(b: &mut ir::Block, refs: &[Vec<Span>], deferred: &[usize]) {
    ir::walk_block_mut(b, &mut |e| {
        if let K::HandleCopy(inner, may_move) = &mut e.kind {
            if *may_move {
                if let K::Local(id) = inner.kind {
                    let after = e.span.hi;
                    let later = deferred.contains(&id) || refs.get(id).map(|r| r.iter().any(|s| s.lo >= after)).unwrap_or(true);
                    if !later {
                        let inner = std::mem::replace(inner, Box::new(ir::Expr::poison(e.span)));
                        e.kind = K::Move(inner);
                        return;
                    }
                }
                *may_move = false;
            }
        }
    });
}

fn through_shared(e: &ir::Expr) -> Option<bool> {
    match &e.kind {
        K::Coerce(Coerce::SharedDeref, b) => match &b.ty {
            Ty::Shared(_, m) => Some(*m),
            _ => None,
        },
        // A locked value is the thread's to change until the lock is released.
        K::Builtin(Builtin::MutexLock | Builtin::RwLockWrite, _) => Some(true),
        // A value locked for reading is shared with other readers.
        K::Builtin(Builtin::RwLockRead, _) => Some(false),
        K::Builtin(Builtin::MapSlot, args) => through_shared(&args[0].expr),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) | K::Index(b, _) => through_shared(b),
        _ => None,
    }
}

/// Whether a place is inside a value locked with `read()`.
fn read_locked(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Builtin(Builtin::RwLockRead, _) => true,
        K::Builtin(Builtin::MapSlot, args) => read_locked(&args[0].expr),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) | K::Index(b, _) => read_locked(b),
        _ => false,
    }
}

fn through_view(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Index(b, _) => matches!(b.ty, Ty::Slice(_) | Ty::Str) || through_view(b),
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Coerce(Coerce::BoxDeref, b) | K::Unwrap(b) => through_view(b),
        _ => false,
    }
}

/// A value made only of literals, which the generated C keeps as static data: a slice of an
/// array like this (a constant's, or a literal's) points at data that is never freed.
pub fn is_static_data(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Char(_) | K::StrLit(_) => true,
        K::Unary(UnOp::Neg, x) => matches!(x.kind, K::Int(_) | K::Float(_)),
        K::Tuple(items) | K::Array(items) => items.iter().all(is_static_data),
        _ => false,
    }
}

/// The value of an integer expression made only of literals and constants, if it is one.
fn const_int(e: &ir::Expr) -> Option<i128> {
    let Ty::Int(k) = e.ty else { return None };
    match &e.kind {
        K::Int(n) => Some(*n),
        K::Unary(UnOp::Neg, x) => const_int(x).map(|v| -v).filter(|v| *v >= k.min() && *v <= k.max()),
        K::Unary(UnOp::BitNot, x) => const_int(x).map(|v| if k.signed() { !v } else { k.max() - v }),
        K::Binary(op, a, b) => fold_int(*op, const_int(a)?, const_int(b)?, k).ok().flatten(),
        _ => None,
    }
}

/// `x op y` on constants of type `k`: its value (none for an operation not worked out here),
/// or what is wrong with it: the rest of the message and a label.
fn fold_int(op: BinOp, x: i128, y: i128, k: IntKind) -> Result<Option<i128>, (String, String)> {
    let wrap = |v: i128| -> i128 {
        let m = 1i128 << k.bits();
        let mut r = v.rem_euclid(m);
        if k.signed() && r > k.max() {
            r -= m;
        }
        r
    };
    let overflow = |v: Option<i128>| match v {
        Some(v) if v >= k.min() && v <= k.max() => Ok(Some(v)),
        Some(v) => Err((format!("does not fit in `{}`", k.name()), format!("this is {}, and `{}` holds {} to {}", v, k.name(), k.min(), k.max()))),
        None => Err((format!("does not fit in `{}`", k.name()), format!("`{}` holds {} to {}", k.name(), k.min(), k.max()))),
    };
    let width = k.bits() as i128;
    match op {
        BinOp::Add => overflow(x.checked_add(y)),
        BinOp::Sub => overflow(x.checked_sub(y)),
        BinOp::Mul => overflow(x.checked_mul(y)),
        BinOp::Div | BinOp::Rem if y == 0 => Err(("divides by zero".to_string(), "the divisor is 0".to_string())),
        // Truncating division and its remainder, as in C.
        BinOp::Div => overflow(Some(x / y)),
        BinOp::Rem if x == k.min() && y == -1 && k.signed() => overflow(None),
        BinOp::Rem => Ok(Some(x % y)),
        BinOp::Shl | BinOp::Shr if y < 0 || y >= width => Err((format!("shifts by {}", y), format!("a shift of `{}` is by 0 to {}", k.name(), width - 1))),
        BinOp::Shl => Ok(Some(wrap(x << y))),
        BinOp::Shr => Ok(Some(x >> y)),
        BinOp::AddWrap => Ok(Some(wrap(x + y))),
        BinOp::SubWrap => Ok(Some(wrap(x - y))),
        BinOp::MulWrap => Ok(x.checked_mul(y).map(wrap)),
        BinOp::BitAnd => Ok(Some(x & y)),
        BinOp::BitOr => Ok(Some(x | y)),
        BinOp::BitXor => Ok(Some(x ^ y)),
        _ => Ok(None),
    }
}

fn is_const_expr(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Char(_) | K::StrLit(_) | K::MathConst(_) | K::Poison => true,
        K::Unary(_, x) | K::Cast(x) => is_const_expr(x),
        K::Binary(_, a, b) => is_const_expr(a) && is_const_expr(b),
        K::Tuple(items) | K::Array(items) => items.iter().all(is_const_expr),
        _ => false,
    }
}

/// A closure's return type to start from, and the expected one it is checked against when
/// that is known. Without one, or with one still partly unknown (`Poison` inside, as
/// `closure_hint` gives), the closure takes the type of its body or of its first `return`;
/// an expected `Result` or optional of an unknown type starts it off as `?` would.
fn closure_ret_start(exp_ret: Option<Ty>) -> (Ty, Option<Ty>) {
    match exp_ret {
        None => (Ty::Poison, None),
        Some(r) if !r.is_poison() => (r.clone(), Some(r)),
        Some(Ty::Result(v, e)) if *v == Ty::Poison && !e.is_poison() => (Ty::Result(v, e), None),
        Some(Ty::Option(v)) if *v == Ty::Poison => (Ty::Option(v), None),
        Some(_) => (Ty::Poison, None),
    }
}

pub fn always_returns(b: &ir::Block) -> bool {
    b.stmts.last().map(stmt_returns).unwrap_or(false)
}

fn stmt_returns(s: &ir::Stmt) -> bool {
    match s {
        ir::Stmt::Return(_) => true,
        ir::Stmt::Expr(e) => expr_diverges(e),
        ir::Stmt::If { then, els: Some(els), .. } => always_returns(then) && always_returns(els),
        ir::Stmt::Match(m) => {
            !m.arms.is_empty()
                && m.arms.iter().all(|a| match &a.body {
                    ir::ArmBody::Block(b) => always_returns(b),
                    ir::ArmBody::Expr(e) => expr_diverges(e),
                })
        }
        ir::Stmt::While { cond, body } => matches!(cond.kind, K::Bool(true)) && !contains_break(body),
        ir::Stmt::Block(b) => always_returns(b),
        _ => false,
    }
}

fn expr_diverges(e: &ir::Expr) -> bool {
    e.ty == Ty::Never
}

/// Whether a `break` in `b` ends the loop `b` is the body of: one written as a statement, or
/// inside an expression, as in `const x = next() ?? break`. Those inside a loop nested in
/// `b` end that loop instead.
fn contains_break(b: &ir::Block) -> bool {
    b.stmts.iter().any(stmt_breaks)
}

fn stmt_breaks(s: &ir::Stmt) -> bool {
    match s {
        ir::Stmt::Break => true,
        ir::Stmt::If { cond, then, els } => {
            let c = match cond {
                ir::Cond::Bool(e) => expr_breaks(e),
                ir::Cond::Some { opt, .. } => expr_breaks(opt),
            };
            c || contains_break(then) || els.as_ref().map(contains_break).unwrap_or(false)
        }
        ir::Stmt::Match(m) => match_breaks(m),
        ir::Stmt::Block(b) => contains_break(b),
        ir::Stmt::Let { init, .. } | ir::Stmt::LetTuple { init, .. } => expr_breaks(init),
        ir::Stmt::Expr(e) | ir::Stmt::Discard(e) | ir::Stmt::Return(Some(e)) => expr_breaks(e),
        ir::Stmt::Assign { place, value, .. } => expr_breaks(place) || expr_breaks(value),
        _ => false,
    }
}

fn match_breaks(m: &ir::Match) -> bool {
    expr_breaks(&m.scrut)
        || m.arms.iter().any(|a| {
            a.guard.as_ref().map(expr_breaks).unwrap_or(false)
                || match &a.body {
                    ir::ArmBody::Block(b) => contains_break(b),
                    ir::ArmBody::Expr(e) => expr_breaks(e),
                }
        })
}

fn expr_breaks(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Block(b, tail) => contains_break(b) || tail.as_ref().map(|t| expr_breaks(t)).unwrap_or(false),
        K::Match(m) => match_breaks(m),
        // A closure's body is a function of its own.
        K::Closure(_) => false,
        _ => ir::children(e).into_iter().any(expr_breaks),
    }
}

// ---------- await lifting ----------
//
// The C state machine can resume only between statements, so every `await` in an async
// function becomes its own `Stmt::Await`, with the operands before it that have side effects
// evaluated into temporaries first, so that evaluation stays left to right.

fn has_await(e: &ir::Expr) -> bool {
    let mut found = false;
    ir::walk_expr(e, &mut |x| {
        if matches!(x.kind, K::Await(_)) {
            found = true;
        }
    });
    found
}

/// No side effects, so evaluating it later gives the same result.
fn lift_simple(e: &ir::Expr) -> bool {
    match &e.kind {
        K::Int(_) | K::Float(_) | K::Bool(_) | K::Char(_) | K::StrLit(_) | K::StringLit(_) | K::Local(_) | K::MathConst(_) | K::NoneLit => true,
        K::Field(b, _) | K::TupleField(b, _) | K::ErrorMessage(b) | K::Len(b) | K::Unary(_, b) | K::Cast(b) | K::Coerce(_, b) => lift_simple(b),
        K::Binary(op, a, b) => !matches!(op, BinOp::Div | BinOp::Rem) && lift_simple(a) && lift_simple(b),
        _ => false,
    }
}

impl<'a> Checker<'a> {
    fn lift_awaits(&mut self, b: &mut ir::Block) {
        let old = std::mem::take(&mut b.stmts);
        for s in old {
            self.lift_stmt(s, &mut b.stmts);
        }
    }

    fn lift_local(&mut self, ty: Ty, kind: LocalKind, span: Span) -> usize {
        let mut c_name = String::from("_aw");
        let mut n = 2;
        while self.cur.c_names.contains(&c_name) {
            c_name = format!("_aw{}", n);
            n += 1;
        }
        self.cur.c_names.insert(c_name.clone());
        let id = self.cur.locals.len();
        self.cur.locals.push(ir::Local { name: "_".into(), ty, c_name, kind, mutable: false, by_ref: false, decl: span, kw: None, sources: vec![] });
        self.cur.local_refs.push(vec![]);
        self.cur.local_loops.push(0);
        id
    }

    /// A local's value at the point where the lifted expression stood.
    fn lifted_value(&self, id: usize, ty: &Ty, span: Span) -> ir::Expr {
        let local = self.mk(K::Local(id), ty.clone(), span);
        if self.is_owned(ty) && self.cur.locals[id].kind == LocalKind::Owning {
            self.mk(K::Move(Box::new(local)), ty.clone(), span)
        } else {
            local
        }
    }

    /// The variable that the branches of a lifted value store it in; none for a value of
    /// no type. It starts empty, so that it can be assigned and dropped like any other.
    fn lift_dest(&mut self, ty: &Ty, span: Span, out: &mut Vec<ir::Stmt>) -> Option<usize> {
        if matches!(ty, Ty::Void | Ty::Never) || ty.is_poison() {
            return None;
        }
        let id = self.lift_local(ty.clone(), LocalKind::Owning, span);
        self.cur.locals[id].mutable = true;
        let init = self.mk(K::Empty, ty.clone(), span);
        out.push(ir::Stmt::Let { local: id, init });
        Some(id)
    }

    /// One branch of a lifted value, as statements that end by storing it.
    fn lift_branch(&mut self, e: ir::Expr, dest: Option<usize>) -> ir::Block {
        let mut stmts = vec![];
        let span = e.span;
        let v = self.lift_expr(e, &mut stmts);
        match dest {
            Some(id) if v.ty != Ty::Never => {
                let place = self.mk(K::Local(id), self.cur.locals[id].ty.clone(), span);
                stmts.push(ir::Stmt::Assign { place, op: None, value: v, span });
            }
            _ => stmts.push(ir::Stmt::Expr(v)),
        }
        ir::Block { stmts }
    }

    /// A guard that waits: its statements run after the patterns bind, and store whether the
    /// arm runs in a variable declared before the `match`.
    fn lift_guard(&mut self, g: ir::Expr, out: &mut Vec<ir::Stmt>) -> ir::Expr {
        if !has_await(&g) {
            return g;
        }
        let span = g.span;
        let dest = self.lift_dest(&Ty::Bool, span, out);
        let b = self.lift_branch(g, dest);
        let tail = self.mk(K::Local(dest.unwrap()), Ty::Bool, span);
        self.mk(K::Block(Box::new(b), Some(Box::new(tail))), Ty::Bool, span)
    }

    fn lift_result(&mut self, dest: Option<usize>, ty: Ty, span: Span) -> ir::Expr {
        match dest {
            Some(id) => self.lifted_value(id, &ty, span),
            None => self.mk(K::Block(Box::new(ir::Block { stmts: vec![] }), None), ty, span),
        }
    }

    fn await_in_branch(&mut self, span: Span) {
        self.err(Diagnostic::new(
            "E0707",
            "`await` cannot be used inside the place that is assigned to or passed as `mut`",
            span,
            "the place is worked out last; `await` in its own statement first, and use the result here",
        ));
    }

    fn lift_block_owned(&mut self, mut b: ir::Block) -> ir::Block {
        self.lift_awaits(&mut b);
        b
    }

    fn lift_stmt(&mut self, s: ir::Stmt, out: &mut Vec<ir::Stmt>) {
        match s {
            ir::Stmt::Let { local, init } => {
                if let K::Await(op) = init.kind {
                    let op = self.lift_expr(*op, out);
                    out.push(ir::Stmt::Await { dest: Some(local), task: op });
                } else {
                    let init = self.lift_expr(init, out);
                    out.push(ir::Stmt::Let { local, init });
                }
            }
            ir::Stmt::LetTuple { locals, init, owning } => {
                let init = self.lift_expr(init, out);
                out.push(ir::Stmt::LetTuple { locals, init, owning });
            }
            ir::Stmt::Discard(e) | ir::Stmt::Expr(e) if matches!(e.kind, K::Await(_)) => {
                let K::Await(op) = e.kind else { unreachable!() };
                let op = self.lift_expr(*op, out);
                out.push(ir::Stmt::Await { dest: None, task: op });
            }
            ir::Stmt::Discard(e) => {
                let e = self.lift_expr(e, out);
                out.push(ir::Stmt::Discard(e));
            }
            ir::Stmt::Expr(e) => {
                let e = self.lift_expr(e, out);
                out.push(ir::Stmt::Expr(e));
            }
            ir::Stmt::Assign { place, op, value, span } => {
                let value = self.lift_expr(value, out);
                if has_await(&place) {
                    self.await_in_branch(place.span);
                }
                out.push(ir::Stmt::Assign { place, op, value, span });
            }
            ir::Stmt::If { cond, then, els } => {
                let cond = match cond {
                    ir::Cond::Bool(c) => ir::Cond::Bool(self.lift_expr(c, out)),
                    ir::Cond::Some { local, opt } => ir::Cond::Some { local, opt: self.lift_expr(opt, out) },
                };
                let then = self.lift_block_owned(then);
                let els = els.map(|e| self.lift_block_owned(e));
                out.push(ir::Stmt::If { cond, then, els });
            }
            ir::Stmt::While { cond, body } => {
                let body = self.lift_block_owned(body);
                if has_await(&cond) {
                    // `while c { b }` becomes `while true { pre; if !c { break } b }`.
                    let mut stmts = vec![];
                    let c = self.lift_expr(cond, &mut stmts);
                    let span = c.span;
                    let not = self.mk(K::Unary(UnOp::Not, Box::new(c)), Ty::Bool, span);
                    stmts.push(ir::Stmt::If { cond: ir::Cond::Bool(not), then: ir::Block { stmts: vec![ir::Stmt::Break] }, els: None });
                    stmts.extend(body.stmts);
                    let t = self.mk(K::Bool(true), Ty::Bool, span);
                    out.push(ir::Stmt::While { cond: t, body: ir::Block { stmts } });
                } else {
                    out.push(ir::Stmt::While { cond, body });
                }
            }
            ir::Stmt::ForRange { var, kind, lo, hi, inclusive, step, body, span } => {
                let lo = self.lift_expr(lo, out);
                let hi = self.lift_expr(hi, out);
                let step = step.map(|s| self.lift_expr(s, out));
                let body = self.lift_block_owned(body);
                out.push(ir::Stmt::ForRange { var, kind, lo, hi, inclusive, step, body, span });
            }
            ir::Stmt::ForEach { index, elem, by_ref, seq, body } => {
                let seq = self.lift_expr(seq, out);
                let body = self.lift_block_owned(body);
                out.push(ir::Stmt::ForEach { index, elem, by_ref, seq, body });
            }
            ir::Stmt::ForSource { source, first, second, seq, body } => {
                let source = match source {
                    ir::IterSource::Split(sep) => ir::IterSource::Split(Box::new(self.lift_expr(*sep, out))),
                    other => other,
                };
                let seq = self.lift_expr(seq, out);
                let body = self.lift_block_owned(body);
                out.push(ir::Stmt::ForSource { source, first, second, seq, body });
            }
            ir::Stmt::Block(b) => {
                let b = self.lift_block_owned(b);
                out.push(ir::Stmt::Block(b));
            }
            ir::Stmt::Match(m) => {
                let ir::Match { scrut, arms, ty, by_ref, chain } = *m;
                let scrut = self.lift_expr(scrut, out);
                let mut new_arms = vec![];
                for arm in arms {
                    let guard = arm.guard.map(|g| self.lift_guard(g, out));
                    let body = match arm.body {
                        ir::ArmBody::Block(b) => ir::ArmBody::Block(self.lift_block_owned(b)),
                        ir::ArmBody::Expr(e) if has_await(&e) => ir::ArmBody::Block(self.lift_branch(e, None)),
                        ir::ArmBody::Expr(e) => ir::ArmBody::Expr(e),
                    };
                    new_arms.push(ir::Arm { pats: arm.pats, guard, body });
                }
                out.push(ir::Stmt::Match(Box::new(ir::Match { scrut, arms: new_arms, ty, by_ref, chain })));
            }
            ir::Stmt::Return(Some(e)) => {
                let e = self.lift_expr(e, out);
                out.push(ir::Stmt::Return(Some(e)));
            }
            ir::Stmt::Assert(e, span) => {
                let e = self.lift_expr(e, out);
                out.push(ir::Stmt::Assert(e, span));
            }
            other => out.push(other),
        }
    }

    /// Lifts children evaluated in order. Those before the last one containing an `await` are
    /// evaluated into temporaries first, unless they have no side effects.
    fn lift_list(&mut self, kids: Vec<(ir::Expr, bool)>, out: &mut Vec<ir::Stmt>) -> Vec<ir::Expr> {
        let Some(last) = kids.iter().rposition(|(k, _)| has_await(k)) else {
            return kids.into_iter().map(|k| k.0).collect();
        };
        let mut res = vec![];
        for (i, (k, must_be_place)) in kids.into_iter().enumerate() {
            if i < last && !lift_simple(&k) {
                if must_be_place {
                    self.await_in_branch(k.span);
                    res.push(k);
                    continue;
                }
                let k = self.lift_expr(k, out);
                let ty = k.ty.clone();
                let span = k.span;
                let owned = self.is_owned(&ty);
                let view = owned && self.category(&k) != Cat::Owned;
                let id = self.lift_local(ty.clone(), if view { LocalKind::View } else { LocalKind::Owning }, span);
                out.push(ir::Stmt::Let { local: id, init: k });
                res.push(self.lifted_value(id, &ty, span));
            } else if i <= last {
                res.push(self.lift_expr(k, out));
            } else {
                res.push(k);
            }
        }
        res
    }

    /// `lift_list` for children worked out in `order` (`ir::Order`), given and given back in
    /// the order of their list.
    fn lift_ordered(&mut self, kids: Vec<(ir::Expr, bool)>, order: &[usize], out: &mut Vec<ir::Stmt>) -> Vec<ir::Expr> {
        if order.is_empty() {
            return self.lift_list(kids, out);
        }
        let mut slots: Vec<Option<(ir::Expr, bool)>> = kids.into_iter().map(Some).collect();
        let ordered = order.iter().map(|&i| slots[i].take().unwrap()).collect();
        let mut back: Vec<Option<ir::Expr>> = order.iter().map(|_| None).collect();
        for (&i, e) in order.iter().zip(self.lift_list(ordered, out)) {
            back[i] = Some(e);
        }
        back.into_iter().map(|e| e.unwrap()).collect()
    }

    fn lift_args(&mut self, args: Vec<ir::Arg>, order: &[usize], out: &mut Vec<ir::Stmt>) -> Vec<ir::Arg> {
        let modes: Vec<ParamMode> = args.iter().map(|a| a.mode).collect();
        let kids = args.into_iter().map(|a| { let p = a.mode == ParamMode::Mut; (a.expr, p) }).collect();
        self.lift_ordered(kids, order, out).into_iter().zip(modes).map(|(expr, mode)| ir::Arg { expr, mode }).collect()
    }

    fn lift_expr(&mut self, e: ir::Expr, out: &mut Vec<ir::Stmt>) -> ir::Expr {
        if !has_await(&e) {
            return e;
        }
        let span = e.span;
        let ty = e.ty.clone();
        let kind = match e.kind {
            K::Await(op) => {
                let op = self.lift_expr(*op, out);
                if ty == Ty::Void {
                    out.push(ir::Stmt::Await { dest: None, task: op });
                    return self.mk(K::Block(Box::new(ir::Block { stmts: vec![] }), None), Ty::Void, span);
                }
                let id = self.lift_local(ty.clone(), LocalKind::Owning, span);
                out.push(ir::Stmt::Await { dest: Some(id), task: op });
                return self.lifted_value(id, &ty, span);
            }
            K::Call(f, t, args, order) => K::Call(f, t, self.lift_args(args, &order, out), order),
            K::Builtin(b, args) => K::Builtin(b, self.lift_args(args, &[], out)),
            K::IfaceCall(n, args, order) => K::IfaceCall(n, self.lift_args(args, &order, out), order),
            K::DynCall(i, m, args, order) => K::DynCall(i, m, self.lift_args(args, &order, out), order),
            K::CallValue(f, args) => {
                // A `mut` argument stays a place, as for a named function.
                let modes = match &f.ty {
                    Ty::Fn(_, _, m) => *m,
                    _ => Modes::READ,
                };
                let mut kids = vec![(*f, false)];
                kids.extend(args.into_iter().enumerate().map(|(i, a)| (a, modes.get(i) == ParamMode::Mut)));
                let mut v = self.lift_list(kids, out);
                let f = v.remove(0);
                K::CallValue(Box::new(f), v)
            }
            K::Binary(op, a, b) if matches!(op, BinOp::And | BinOp::Or) => {
                if has_await(&b) {
                    // `a && await b()`: the right side runs, and waits, only when it is needed.
                    let dest = self.lift_dest(&ty, span, out);
                    let a = self.lift_expr(*a, out);
                    let place = self.mk(K::Local(dest.unwrap()), Ty::Bool, span);
                    out.push(ir::Stmt::Assign { place: place.clone(), op: None, value: a, span });
                    let cond = if op == BinOp::And { place } else { self.mk(K::Unary(UnOp::Not, Box::new(place)), Ty::Bool, span) };
                    let then = self.lift_branch(*b, dest);
                    out.push(ir::Stmt::If { cond: ir::Cond::Bool(cond), then, els: None });
                    return self.lifted_value(dest.unwrap(), &ty, span);
                }
                K::Binary(op, Box::new(self.lift_expr(*a, out)), b)
            }
            K::Binary(op, a, b) => {
                let mut v = self.lift_list(vec![(*a, false), (*b, false)], out);
                let b = v.pop().unwrap();
                let a = v.pop().unwrap();
                K::Binary(op, Box::new(a), Box::new(b))
            }
            K::Index(a, b) => {
                let p = is_place(&a);
                let mut v = self.lift_list(vec![(*a, p), (*b, false)], out);
                let b = v.pop().unwrap();
                let a = v.pop().unwrap();
                K::Index(Box::new(a), Box::new(b))
            }
            K::SliceRange(a, b, c, inc) => {
                let p = is_place(&a);
                let mut v = self.lift_list(vec![(*a, p), (*b, false), (*c, false)], out);
                let c = v.pop().unwrap();
                let b = v.pop().unwrap();
                let a = v.pop().unwrap();
                K::SliceRange(Box::new(a), Box::new(b), Box::new(c), inc)
            }
            K::Interp(parts) => {
                let mut kids = vec![];
                let mut shape = vec![];
                for p in parts {
                    match p {
                        ir::IPart::Lit(s) => shape.push(Err(s)),
                        ir::IPart::Expr(x, spec) => {
                            kids.push((x, false));
                            shape.push(Ok(spec));
                        }
                    }
                }
                let mut vals = self.lift_list(kids, out).into_iter();
                K::Interp(
                    shape
                        .into_iter()
                        .map(|s| match s {
                            Err(l) => ir::IPart::Lit(l),
                            Ok(spec) => ir::IPart::Expr(vals.next().unwrap(), spec),
                        })
                        .collect(),
                )
            }
            K::StructLit(id, vals, order) => K::StructLit(id, self.lift_ordered(vals.into_iter().map(|v| (v, false)).collect(), &order, out), order),
            K::Variant(e2, v2, vals, order) => K::Variant(e2, v2, self.lift_ordered(vals.into_iter().map(|v| (v, false)).collect(), &order, out), order),
            K::Tuple(vals) => K::Tuple(self.lift_list(vals.into_iter().map(|v| (v, false)).collect(), out)),
            K::Array(vals) => K::Array(self.lift_list(vals.into_iter().map(|v| (v, false)).collect(), out)),
            K::ListLit(vals) => K::ListLit(self.lift_list(vals.into_iter().map(|v| (v, false)).collect(), out)),
            K::Coalesce(a, b, bo) => {
                if !has_await(&b) {
                    K::Coalesce(Box::new(self.lift_expr(*a, out)), b, bo)
                } else {
                    // `a ?? await b()`: the fallback is worked out first, and only when `a`
                    // has no value; then `??` chooses between the two as before.
                    let a = self.lift_expr(*a, out);
                    let (aty, asp) = (a.ty.clone(), a.span);
                    let view = self.is_owned(&aty) && self.category(&a) != Cat::Owned;
                    let aid = self.lift_local(aty.clone(), if view { LocalKind::View } else { LocalKind::Owning }, asp);
                    out.push(ir::Stmt::Let { local: aid, init: a });
                    let place = self.mk(K::Local(aid), aty.clone(), asp);
                    let test = if matches!(aty, Ty::Option(_)) { Builtin::IsNone } else { Builtin::IsError };
                    let missing = self.mk(K::Builtin(test, vec![ir::Arg { expr: place, mode: ParamMode::Read }]), Ty::Bool, asp);
                    let (bty, bsp) = (b.ty.clone(), b.span);
                    let dest = self.lift_dest(&bty, bsp, out);
                    let then = self.lift_branch(*b, dest);
                    out.push(ir::Stmt::If { cond: ir::Cond::Bool(missing), then, els: None });
                    let a2 = if bo { self.mk(K::Local(aid), aty, asp) } else { self.lifted_value(aid, &aty, asp) };
                    let b2 = match dest {
                        Some(id) if bo => self.mk(K::Local(id), bty, bsp),
                        _ => self.lift_result(dest, bty, bsp),
                    };
                    K::Coalesce(Box::new(a2), Box::new(b2), bo)
                }
            }
            // A value whose branches wait becomes statements: each branch stores its value in
            // a variable, which stands where the value was.
            K::If(c, a, b) => {
                if !has_await(&a) && !has_await(&b) {
                    K::If(Box::new(self.lift_expr(*c, out)), a, b)
                } else {
                    let c = self.lift_expr(*c, out);
                    let dest = self.lift_dest(&ty, span, out);
                    let then = self.lift_branch(*a, dest);
                    let els = self.lift_branch(*b, dest);
                    out.push(ir::Stmt::If { cond: ir::Cond::Bool(c), then, els: Some(els) });
                    return self.lift_result(dest, ty, span);
                }
            }
            K::Match(m) => {
                let ir::Match { scrut, arms, ty: mty, by_ref, chain } = *m;
                let waits = arms.iter().any(|a| {
                    a.guard.as_ref().map(has_await).unwrap_or(false)
                        || match &a.body {
                            ir::ArmBody::Expr(x) => has_await(x),
                            ir::ArmBody::Block(b) => {
                                let mut found = false;
                                ir::walk_block(b, &mut |x| found |= matches!(x.kind, K::Await(_)));
                                found
                            }
                        }
                });
                let scrut = self.lift_expr(scrut, out);
                if !waits {
                    K::Match(Box::new(ir::Match { scrut, arms, ty: mty, by_ref, chain }))
                } else {
                    let dest = self.lift_dest(&ty, span, out);
                    let arms = arms
                        .into_iter()
                        .map(|arm| {
                            let guard = arm.guard.map(|g| self.lift_guard(g, out));
                            let body = match arm.body {
                                ir::ArmBody::Expr(x) => self.lift_branch(x, dest),
                                ir::ArmBody::Block(b) => self.lift_block_owned(b),
                            };
                            ir::Arm { pats: arm.pats, guard, body: ir::ArmBody::Block(body) }
                        })
                        .collect();
                    out.push(ir::Stmt::Match(Box::new(ir::Match { scrut, arms, ty: Ty::Void, by_ref, chain })));
                    return self.lift_result(dest, ty, span);
                }
            }
            K::Block(b, tail) => {
                let dest = self.lift_dest(&ty, span, out);
                let mut b = self.lift_block_owned(*b);
                if let Some(t) = tail {
                    b.stmts.extend(self.lift_branch(*t, dest).stmts);
                }
                out.push(ir::Stmt::Block(b));
                return self.lift_result(dest, ty, span);
            }
            K::Iter(mut l) => {
                let read = |expr| ir::Arg { expr, mode: ParamMode::Read };
                let mut parts = vec![read(std::mem::replace(&mut l.seq, ir::Expr::poison(span)))];
                parts.extend(l.stages.iter_mut().filter(|s| s.kind.counts()).map(|s| read(s.body.take().unwrap())));
                if parts.len() == 1 {
                    l.seq = self.lift_expr(parts.remove(0).expr, out);
                } else {
                    let mut parts = self.lift_args(parts, &[], out).into_iter().map(|a| a.expr);
                    l.seq = parts.next().unwrap();
                    for (s, n) in l.stages.iter_mut().filter(|s| s.kind.counts()).zip(parts) {
                        s.body = Some(n);
                    }
                }
                K::Iter(l)
            }
            K::Field(b, i) => K::Field(Box::new(self.lift_expr(*b, out)), i),
            K::TupleField(b, i) => K::TupleField(Box::new(self.lift_expr(*b, out)), i),
            K::ErrorMessage(b) => K::ErrorMessage(Box::new(self.lift_expr(*b, out))),
            K::Len(b) => K::Len(Box::new(self.lift_expr(*b, out))),
            K::Unary(op, b) => K::Unary(op, Box::new(self.lift_expr(*b, out))),
            K::Cast(b) => K::Cast(Box::new(self.lift_expr(*b, out))),
            K::Coerce(c, b) => K::Coerce(c, Box::new(self.lift_expr(*b, out))),
            K::Move(b) => K::Move(Box::new(self.lift_expr(*b, out))),
            K::Try(b, conv) => K::Try(Box::new(self.lift_expr(*b, out)), conv),
            K::Unwrap(b) => K::Unwrap(Box::new(self.lift_expr(*b, out))),
            K::ErrorNew(b) => K::ErrorNew(Box::new(self.lift_expr(*b, out))),
            K::SharedNew(b) => K::SharedNew(Box::new(self.lift_expr(*b, out))),
            K::WeakNew(b) => K::WeakNew(Box::new(self.lift_expr(*b, out))),
            K::HandleCopy(b, m) => K::HandleCopy(Box::new(self.lift_expr(*b, out)), m),
            other => other,
        };
        ir::Expr { kind, ty, span }
    }
}

// ---------- the editor index ----------

use crate::index::{Kind as IxKind, Member};

/// The blocks of `builtin_doc` with static functions, for the key of completion after them.
const BUILTIN_STATIC_TYPES: &[&str] = &["integer", "float", "String", "List", "Map", "Set", "Box", "Arena", "Mutex", "RwLock", "Atomic", "Channel"];

/// The methods of built-in types, for completion: (name, signature).
fn builtin_members(t: &Ty) -> &'static [(&'static str, &'static str)] {
    match t {
        Ty::Str | Ty::String => &[
            ("len", "len: i64"),
            ("is_empty", "fn is_empty(): bool"),
            ("starts_with", "fn starts_with(prefix: str): bool"),
            ("ends_with", "fn ends_with(suffix: str): bool"),
            ("contains", "fn contains(part: str): bool"),
            ("contains_char", "fn contains_char(c: char): bool"),
            ("find", "fn find(part: str): i64?"),
            ("rfind", "fn rfind(part: str): i64?"),
            ("trim", "fn trim(): str"),
            ("strip_prefix", "fn strip_prefix(prefix: str): str?"),
            ("strip_suffix", "fn strip_suffix(suffix: str): str?"),
            ("split_once", "fn split_once(separator: str): (str, str)?"),
            ("take_chars", "fn take_chars(count: i64): str"),
            ("shorten", "fn shorten(count: i64): String"),
            ("is_char_boundary", "fn is_char_boundary(offset: i64): bool"),
            ("floor_char_boundary", "fn floor_char_boundary(offset: i64): i64"),
            ("ceil_char_boundary", "fn ceil_char_boundary(offset: i64): i64"),
            ("to_upper", "fn to_upper(): String"),
            ("to_lower", "fn to_lower(): String"),
            ("replace", "fn replace(from: str, to: str): String"),
            ("repeat", "fn repeat(count: i64): String"),
            ("split", "fn split(separator: str): iterator of str"),
            ("lines", "fn lines(): iterator of str"),
            ("chars", "fn chars(): iterator of char"),
            ("bytes", "fn bytes(): iterator of u8"),
            ("copy", "fn copy(): String"),
            ("to_c", "fn to_c(): CString"),
            ("push", "fn push(text: str)"),
            ("push_char", "fn push_char(c: char)"),
            ("clear", "fn clear()"),
            ("get_unchecked", "unsafe fn get_unchecked(index: i64): u8"),
        ],
        Ty::List(_) => &[
            ("len", "len: i64"),
            ("push", "fn push(value: T)"),
            ("pop", "fn pop(): T?"),
            ("insert", "fn insert(index: i64, value: T)"),
            ("remove", "fn remove(index: i64): T"),
            ("swap", "fn swap(a: i64, b: i64)"),
            ("clear", "fn clear()"),
            ("truncate", "fn truncate(len: i64)"),
            ("contains", "fn contains(value: T): bool"),
            ("index_of", "fn index_of(value: T): i64?"),
            ("first", "fn first(): T?"),
            ("last", "fn last(): T?"),
            ("sort", "fn sort()"),
            ("sort_by", "fn sort_by(less: fn(T, T): bool)"),
            ("retain", "fn retain(keep: fn(T): bool)"),
            ("reverse", "fn reverse()"),
            ("extend", "fn extend(items: [T])"),
            ("iter", "fn iter(): iterator of T"),
            ("join", "fn join(separator: str): String"),
            ("copy", "fn copy(): List<T>"),
            ("get_unchecked", "unsafe fn get_unchecked(index: i64): &mut T"),
        ],
        Ty::Slice(_) | Ty::Array(..) => &[
            ("len", "len: i64"),
            ("contains", "fn contains(value: T): bool"),
            ("index_of", "fn index_of(value: T): i64?"),
            ("first", "fn first(): T?"),
            ("last", "fn last(): T?"),
            ("iter", "fn iter(): iterator of T"),
            ("join", "fn join(separator: str): String"),
            ("sort", "fn sort()"),
            ("sort_by", "fn sort_by(less: fn(T, T): bool)"),
            ("reverse", "fn reverse()"),
            ("swap", "fn swap(a: i64, b: i64)"),
            ("copy", "fn copy(): List<T>"),
            ("get_unchecked", "unsafe fn get_unchecked(index: i64): &mut T"),
        ],
        Ty::Map(..) => &[
            ("len", "len: i64"),
            ("get", "fn get(key: K): V?"),
            ("get_or_insert", "fn get_or_insert(key: K, start: V): &mut V"),
            ("remove", "fn remove(key: K): V?"),
            ("contains", "fn contains(key: K): bool"),
            ("clear", "fn clear()"),
            ("keys", "fn keys(): iterator of K"),
            ("values", "fn values(): iterator of V"),
            ("entries", "fn entries(): iterator of (K, V)"),
            ("copy", "fn copy(): Map<K, V>"),
        ],
        Ty::Set(_) => &[
            ("len", "len: i64"),
            ("insert", "fn insert(value: T): bool"),
            ("contains", "fn contains(value: T): bool"),
            ("remove", "fn remove(value: T): bool"),
            ("clear", "fn clear()"),
            ("iter", "fn iter(): iterator of T"),
        ],
        Ty::Iter(_) => &[
            ("map", "fn map(f: fn(T): U): iterator of U"),
            ("filter", "fn filter(keep: fn(T): bool): iterator of T"),
            ("enumerate", "fn enumerate(): iterator of (i64, T)"),
            ("take", "fn take(count: i64): iterator of T"),
            ("skip", "fn skip(count: i64): iterator of T"),
            ("to_list", "fn to_list(): List<T>"),
            ("find", "fn find(test: fn(T): bool): T?"),
            ("position", "fn position(test: fn(T): bool): i64?"),
            ("first", "fn first(): T?"),
            ("last", "fn last(): T?"),
            ("sum", "fn sum(): T"),
            ("count", "fn count(): i64"),
            ("any", "fn any(test: fn(T): bool): bool"),
            ("all", "fn all(test: fn(T): bool): bool"),
        ],
        Ty::Option(_) => &[("is_some", "fn is_some(): bool"), ("is_none", "fn is_none(): bool"), ("copy", "fn copy(): T?")],
        Ty::Result(..) => &[("is_ok", "fn is_ok(): bool"), ("is_error", "fn is_error(): bool"), ("ok", "fn ok(): T?"), ("err", "fn err(): E?")],
        Ty::Error => &[("message", "message: String")],
        Ty::Task(_) => &[("wait", "fn wait(): T"), ("cancel", "fn cancel()"), ("is_done", "fn is_done(): bool"), ("detach", "fn detach()")],
        Ty::Mutex(_) => &[("lock", "fn lock(): &mut T")],
        Ty::Channel(_) => &[
            ("send", "fn send(value: T)"),
            ("receive", "fn receive(): Task<T?>"),
            ("receive_blocking", "fn receive_blocking(): T?"),
            ("receive_timeout", "fn receive_timeout(ms: i64): Task<Result<T?>>"),
            ("receive_timeout_blocking", "fn receive_timeout_blocking(ms: i64): Result<T?>"),
            ("try_receive", "fn try_receive(): T?"),
            ("close", "fn close()"),
            ("is_closed", "fn is_closed(): bool"),
        ],
        Ty::RwLock(_) => &[("read", "fn read(): &T"), ("write", "fn write(): &mut T")],
        Ty::Atomic(_) => &[
            ("load", "fn load(): T"),
            ("store", "fn store(value: T)"),
            ("swap", "fn swap(value: T): T"),
            ("compare_exchange", "fn compare_exchange(expected: T, new: T): bool"),
            ("fetch_add", "fn fetch_add(n: T): T"),
            ("fetch_sub", "fn fetch_sub(n: T): T"),
            ("fetch_max", "fn fetch_max(n: T): T"),
            ("fetch_min", "fn fetch_min(n: T): T"),
        ],
        Ty::Weak(..) => &[("get", "fn get(): shared T?")],
        Ty::CString => &[("len", "len: i64"), ("ptr", "ptr: *u8")],
        Ty::Arena => &[("alloc", "fn alloc<T>(count: i64): *T"), ("release", "fn release()")],
        _ => &[],
    }
}

/// The standard library modules with a public item of this name: the built-in ones and those
/// written in Uni, whose sources are read for their `pub` declarations once.
fn std_exporters(name: &str) -> Vec<&'static str> {
    static EXPORTS: std::sync::OnceLock<Vec<(&'static str, Vec<String>)>> = std::sync::OnceLock::new();
    let all = EXPORTS.get_or_init(|| {
        let mut out: Vec<(&'static str, Vec<String>)> = ["math", "io", "fs", "os", "time"].iter().map(|m| (*m, std_module_members(m).iter().map(|s| s.to_string()).collect())).collect();
        for (m, text) in crate::modules::std_sources() {
            let mut names = vec![];
            for line in text.lines() {
                let Some(rest) = line.strip_prefix("pub ").or_else(|| line.strip_prefix("export ")) else { continue };
                let rest = rest.strip_prefix("async ").unwrap_or(rest);
                let mut words = rest.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty());
                if let (Some("fn" | "struct" | "enum" | "const" | "interface" | "type"), Some(n)) = (words.next(), words.next()) {
                    names.push(n.to_string());
                }
            }
            out.push((m, names));
        }
        out
    });
    all.iter().filter(|(_, names)| names.iter().any(|n| n == name)).map(|(m, _)| *m).collect()
}

/// The built-in modules' members worth offering after `math.`, `fs.` and the like.
fn std_module_members(m: &str) -> &'static [&'static str] {
    match m {
        "math" => &["sqrt", "abs", "floor", "ceil", "round", "pow", "sin", "cos", "tan", "atan2", "exp", "ln", "min", "max", "clamp", "PI", "E", "TAU", "INF"],
        "io" => &["read_line", "read_all", "write", "ewrite", "flush"],
        "fs" => &["read_text", "read_bytes", "write_text", "write_bytes", "append_text", "exists", "is_dir", "list_dir", "create_dir", "remove", "rename"],
        "os" => &["args", "env", "exit", "cwd", "home", "caches", "documents", "peak_memory", "TARGET"],
        "time" => &["now_ms", "now_us", "sleep", "sleep_blocking"],
        "dev" => &["keep", "checkpoint"],
        "bench" => &["keep"],
        "testing" => &["skip"],
        _ => &[],
    }
}

impl<'a> Checker<'a> {
    /// Whether `base` names a built-in module, without reporting a missing import.
    fn module_of_quiet(&self, base: &ast::Expr) -> bool {
        matches!(&base.kind, ast::ExprKind::Name(n) if self.is_built_in_module(&n.name))
    }

    /// `fn name(a: A, mut b: B): R`, and the parameters one by one.
    fn signature(&self, f: usize) -> (String, Vec<String>) {
        let info = &self.fns[f];
        let mut params = vec![];
        for p in &info.params {
            if p.is_self {
                continue;
            }
            let mode = match p.mode {
                ParamMode::Mut => "mut ",
                ParamMode::Own => "own ",
                ParamMode::Read => "",
            };
            params.push(format!("{}{}: {}", mode, p.name, self.show(&p.ty)));
        }
        let this = info.params.first().filter(|p| p.is_self).map(|p| match p.mode {
            ParamMode::Mut => "mut self",
            ParamMode::Own => "own self",
            ParamMode::Read => "self",
        });
        let all: Vec<String> = this.map(|t| t.to_string()).into_iter().chain(params.iter().cloned()).collect();
        let ret = if info.ret == Ty::Void { String::new() } else { format!(": {}{}", if info.ret_ref { "&" } else { "" }, self.show(&info.ret)) };
        let owner = match &info.owner {
            Some(t) => format!("{}.", self.show(t)),
            None => String::new(),
        };
        let name = info.test_name.clone().map(|t| format!("test \"{}\"", t)).unwrap_or_else(|| format!("{}fn {}{}", if info.is_async { "async " } else { "" }, owner, info.name));
        // The function's own type parameters, with their bounds: `<T: Ord>`.
        let own: Vec<String> = if info.name == "closure" || info.name.starts_with("async closure") { vec![] } else { self.own_tparams(f) }
            .iter()
            .map(|&p| {
                let bounds: Vec<String> = self.tparams[p as usize].bounds.iter().map(|b| self.bound_name(*b)).collect();
                let n = self.tparams[p as usize].name.clone();
                if bounds.is_empty() { n } else { format!("{}: {}", n, bounds.join(" + ")) }
            })
            .collect();
        let name = if own.is_empty() { name } else { format!("{}<{}>", name, own.join(", ")) };
        (format!("{}({}){}", name, all.join(", "), ret), params)
    }

    fn fn_member(&self, name: &str, f: usize) -> Member {
        let (label, _) = self.signature(f);
        let params = self.fns[f].params.iter().filter(|p| !p.is_self && p.default.is_none()).map(|p| p.name.clone()).collect();
        Member { name: name.to_string(), kind: if self.fns[f].owner.is_some() { IxKind::Method } else { IxKind::Function }, detail: label, params: Some(params), doc: self.fns[f].decl.and_then(|d| d.doc.as_ref()).map(|d| d.text.clone()), deprecated: self.is_deprecated(Sym::Fn(f)) }
    }

    /// What may follow a dot after a value of type `t`.
    fn members_of(&self, t: &Ty) -> Vec<Member> {
        let mut out = vec![];
        let outer = t;
        let t = match t {
            Ty::Shared(i, _) | Ty::Boxed(i) => &**i,
            other => other,
        };
        match t {
            Ty::Struct(sid) => {
                // Only what this module may use: other modules' members marked `pub`.
                for (fi, f) in self.structs[*sid].fields.iter().enumerate() {
                    if !self.member_visible(f.span, self.field_public(*sid, fi)) {
                        continue;
                    }
                    let doc = self.structs[*sid].decl.fields.iter().find(|d| d.name.name == f.name).and_then(|d| d.doc.as_ref()).map(|d| d.text.clone());
                    out.push(Member { name: f.name.clone(), kind: IxKind::Field, detail: format!("{}: {}", f.name, self.show(&f.ty)), params: None, doc, deprecated: self.is_deprecated(Sym::Field(*sid, fi)) });
                }
                let tid = self.structs[*sid].template.as_ref().map(|t| t.0).unwrap_or(*sid);
                let mut methods: Vec<(&String, &usize)> = self.structs[*sid].methods.iter().chain(self.structs[tid].methods.iter()).collect();
                methods.sort();
                methods.dedup_by(|a, b| a.0 == b.0);
                for (n, f) in methods {
                    if self.fns[*f].params.first().map(|p| p.is_self).unwrap_or(false) && self.member_visible(self.fns[*f].span, self.fns[*f].public) {
                        out.push(self.fn_member(n, *f));
                    }
                }
            }
            Ty::Enum(eid) => {
                let tid = self.enums[*eid].template.as_ref().map(|t| t.0).unwrap_or(*eid);
                let mut methods: Vec<(&String, &usize)> = self.enums[*eid].methods.iter().chain(self.enums[tid].methods.iter()).collect();
                methods.sort();
                methods.dedup_by(|a, b| a.0 == b.0);
                for (n, f) in methods {
                    if self.fns[*f].params.first().map(|p| p.is_self).unwrap_or(false) && self.member_visible(self.fns[*f].span, self.fns[*f].public) {
                        out.push(self.fn_member(n, *f));
                    }
                }
            }
            Ty::Tuple(ts) => {
                for (i, x) in ts.iter().enumerate() {
                    out.push(Member { name: i.to_string(), kind: IxKind::Field, detail: self.show(x), params: None, doc: None, deprecated: false });
                }
            }
            _ => {}
        }
        for (name, sig) in builtin_members(t) {
            let doc = crate::builtin_doc::member(t, name, false).map(|(_, e)| e.doc.clone()).filter(|d| !d.is_empty());
            let is_fn = sig.starts_with("fn ");
            let params = if is_fn {
                let inner = &sig[sig.find('(').map(|i| i + 1).unwrap_or(0)..sig.rfind(')').unwrap_or(sig.len())];
                Some(if inner.is_empty() { vec![] } else { inner.split(", ").map(|p| p.split(':').next().unwrap_or("").to_string()).collect() })
            } else {
                None
            };
            out.push(Member { name: name.to_string(), kind: if is_fn { IxKind::Method } else { IxKind::Field }, detail: sig.to_string(), params, doc, deprecated: false });
        }
        // `.copy()` of a box or a handle copies the box or the object, giving the same type.
        if !std::ptr::eq(outer, t) {
            out.retain(|m| m.name != "copy");
        }
        if !matches!(t, Ty::Poison | Ty::Void | Ty::Never) && !out.iter().any(|m| m.name == "copy") {
            out.push(Member { name: "copy".into(), kind: IxKind::Method, detail: format!("fn copy(): {}", self.show(outer)), params: Some(vec![]), doc: None, deprecated: false });
        }
        out
    }

    fn sym_member(&self, name: &str, sym: Sym) -> Option<Member> {
        let deprecated = self.is_deprecated(sym);
        Some(Member { deprecated, ..self.sym_member_plain(name, sym)? })
    }

    fn sym_member_plain(&self, name: &str, sym: Sym) -> Option<Member> {
        Some(match sym {
            Sym::Fn(f) => self.fn_member(name, f),
            Sym::Struct(i) => Member { name: name.into(), kind: IxKind::Struct, detail: format!("struct {}", name), params: None, doc: self.structs[i].decl.doc.as_ref().map(|d| d.text.clone()), deprecated: false },
            Sym::Enum(i) => Member { name: name.into(), kind: IxKind::Enum, detail: format!("enum {}", name), params: None, doc: self.enums[i].decl.doc.as_ref().map(|d| d.text.clone()), deprecated: false },
            Sym::Const(i) => Member { name: name.into(), kind: IxKind::Constant, detail: format!("const {}", name), params: None, doc: self.consts[i].decl.doc.as_ref().map(|d| d.text.clone()), deprecated: false },
            Sym::Iface(i) => Member { name: name.into(), kind: IxKind::Interface, detail: format!("interface {}", name), params: None, doc: self.ifaces[i].decl.doc.as_ref().map(|d| d.text.clone()), deprecated: false },
            Sym::Module(_) => Member { name: name.into(), kind: IxKind::Module, detail: format!("module {}", name), params: None, doc: None, deprecated: false },
            Sym::Alias(i) => Member { name: name.into(), kind: IxKind::Struct, detail: format!("type {}", name), params: None, doc: self.aliases[i].0.doc.as_ref().map(|d| d.text.clone()), deprecated: false },
            _ => return None,
        })
    }

    /// A fix that adds every method of interface `i` the type named at `tspan` lacks, each
    /// with the interface's signature and a body that stops the program, at the end of the
    /// type's body.
    fn missing_methods_fix(&self, tspan: Span, i: usize, methods: &HashMap<String, usize>) -> Option<crate::diag::Fix> {
        let file = &self.src.files[self.src.file_index(tspan.lo)];
        let toks = crate::lexer::lex_range(&self.src.text, tspan.hi as usize, file.base + file.len, false).ok()?;
        let open = toks.iter().position(|t| t.tok == crate::lexer::Tok::LBrace)?;
        let mut depth = 0;
        let mut close = None;
        for t in &toks[open..] {
            match t.tok {
                crate::lexer::Tok::LBrace => depth += 1,
                crate::lexer::Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(t.span.lo as usize);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        let text = &self.src.text;
        let line_start = text[..close].rfind('\n').map(|i| i + 1).unwrap_or(0);
        if !text[line_start..close].trim().is_empty() || line_start <= toks[open].span.hi as usize {
            return None;
        }
        let iface = &self.ifaces[i];
        let mut added = vec![];
        let mut names = vec![];
        for m in &iface.decl.methods {
            if methods.contains_key(&m.name.name) {
                continue;
            }
            // The signature as the interface writes it, attributes and all.
            let lo = m.attrs.iter().map(|a| a.span.lo.saturating_sub(1)).chain([m.span.lo, m.name.span.lo]).min()? as usize;
            let hi = [m.span.hi, m.ret.as_ref().map(|r| r.span().hi).unwrap_or(0), m.params.last().map(|p| p.span.hi).unwrap_or(0)].into_iter().max()? as usize;
            // Its later lines keep their indentation relative to the first.
            let lo = lo + text[lo..].len() - text[lo..].trim_start().len();
            let col = lo - text[..lo].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let sig: Vec<String> = text[lo..hi]
                .trim()
                .lines()
                .enumerate()
                .map(|(k, l)| {
                    let strip = (l.len() - l.trim_start().len()).min(col);
                    if k == 0 { l.to_string() } else { format!("    {}", &l[strip..]) }
                })
                .collect();
            added.push(format!("    {} {{\n        panic(\"not written yet\")\n    }}\n", sig.join("\n")));
            names.push(format!("`{}`", m.name.name));
        }
        if added.is_empty() {
            return None;
        }
        let body_empty = text[toks[open].span.hi as usize..line_start].trim().is_empty();
        let insert = if body_empty { added.join("\n") } else { format!("\n{}", added.join("\n")) };
        Some(crate::diag::Fix { description: format!("add the method{} {} that `{}` requires", if names.len() == 1 { "" } else { "s" }, names.join(", "), iface.name), safe: false, edits: vec![edit(Span::empty_at(line_start as u32), insert)] })
    }

    /// Where a type is declared, for go to type definition: the struct, enum, interface or
    /// type parameter it names, looking through lists, optionals, handles and the like.
    fn ty_decl_span(&self, t: &Ty) -> Option<Span> {
        let found = match t {
            Ty::Struct(i) => Some(self.structs[self.structs[*i].template.as_ref().map(|t| t.0).unwrap_or(*i)].span),
            Ty::Enum(i) => Some(self.enums[self.enums[*i].template.as_ref().map(|t| t.0).unwrap_or(*i)].span),
            Ty::Any(i) => Some(self.ifaces[*i].span),
            Ty::Param(p) => self.tparams.get(*p as usize).map(|p| p.span),
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) | Ty::Range(e) | Ty::Iter(e) | Ty::Shared(e, _) | Ty::Weak(e, _) | Ty::Task(e) | Ty::Mutex(e) | Ty::Channel(e) | Ty::RwLock(e) | Ty::Atomic(e) | Ty::Set(e) => self.ty_decl_span(e),
            Ty::Result(a, b) | Ty::Map(b, a) => self.ty_decl_span(a).or_else(|| self.ty_decl_span(b)),
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.ty_decl_span(t)),
            Ty::Fn(_, r, _) => self.ty_decl_span(r),
            _ => None,
        };
        found.filter(|s| *s != Span::default())
    }

    /// A name after a dot that follows a value: record what could stand there.
    fn index_dot(&mut self, name: &ast::Ident, t: &Ty) {
        let Some(ix) = self.index.clone() else { return };
        let key = (t.clone(), self.cur_module);
        let members = match self.index_members.get(&key) {
            Some(m) => m.clone(),
            None => {
                let m = std::sync::Arc::new(self.members_of(t));
                self.index_members.insert(key, m.clone());
                m
            }
        };
        ix.borrow_mut().dots.push(crate::index::Dot { at: name.span.lo, members });
        let inner = match t {
            Ty::Shared(i, _) | Ty::Boxed(i) if !matches!(**i, Ty::Any(_)) && crate::builtin_doc::member(t, &name.name, false).is_none() => &**i,
            other => other,
        };
        if let Some((key, _)) = crate::builtin_doc::member(inner, &name.name, false) {
            self.index_builtin(key, name.span);
        }
    }

    /// A use of a built-in function, type, method or module, for hover and go to definition.
    fn index_builtin(&mut self, key: String, span: Span) {
        if self.index.is_some() && crate::builtin_doc::get(&key).is_some() {
            self.index_builtin_refs.push((key, span));
        }
    }

    /// Whether `f` is a static function this module may call, for completion after `Type.`.
    fn static_member(&self, f: usize) -> bool {
        !self.fns[f].params.first().map(|p| p.is_self).unwrap_or(false) && self.member_visible(self.fns[f].span, self.fns[f].public)
    }

    /// A name after a dot that follows a module or a type: `json.`, `Shape.`, `List<i64>.`.
    fn index_static_dot(&mut self, base: &ast::Expr, name: &ast::Ident) {
        let Some(ix) = self.index.clone() else { return };
        // `math.sqrt`: the modules built into the compiler are documented with the built-ins.
        if let ast::ExprKind::Name(n) = &base.kind {
            if self.is_built_in_module(&n.name) {
                self.index_builtin(format!("module {}", n.name), n.span);
                self.index_builtin(format!("{}.{}", n.name, name.name), name.span);
            }
        }
        if ix.borrow().dots.iter().rev().take(4).any(|d| d.at == name.span.lo) {
            return;
        }
        // `c.strlen`: everything the imported C headers declare.
        if let (Some(alias), ast::ExprKind::Name(n)) = (self.c_namespace(base), &base.kind) {
            let hover = self.c_headers.iter().map(|h| format!("import {} \"{}\"", if alias == "c" { "c".to_string() } else { format!("c as {}", alias) }, h)).collect::<Vec<_>>().join("\n");
            let decl = self.c_aliases.get(&alias).copied().unwrap_or(n.span);
            ix.borrow_mut().uses.push(crate::index::Use { span: n.span, decl, kind: IxKind::Module, hover, mutable: false });
            let key = (5, 0, self.cur_module);
            let members = match self.index_static_members.get(&key) {
                Some(m) => m.clone(),
                None => {
                    let catalog = self.c_catalog().unwrap_or_default();
                    let members: Vec<Member> = catalog
                        .public()
                        .into_iter()
                        .map(|(n, d)| Member {
                            name: n.clone(),
                            kind: d.kind,
                            detail: d.detail.clone(),
                            params: d.params.as_ref().map(|ps| ps.iter().enumerate().map(|(i, p)| p.as_deref().map(crate::c_catalog::param_name).unwrap_or(&format!("arg{}", i + 1)).to_string()).collect()),
                            doc: d.file.file_name().map(|f| format!("Declared in `{}`", f.to_string_lossy())),
                            deprecated: false,
                        })
                        .collect();
                    let m = std::sync::Arc::new(members);
                    self.index_static_members.insert(key, m.clone());
                    m
                }
            };
            ix.borrow_mut().dots.push(crate::index::Dot { at: name.span.lo, members });
            return;
        }
        // Worked out once for each module or type: a large program calls `module.f(...)` often.
        let key = if let Some(m) = self.imported_module(base) {
            (0, m)
        } else if let ast::ExprKind::Name(n) = &base.kind {
            if self.lookup_local(&n.name).is_some() {
                return;
            }
            match (STD_MODULES.iter().position(|m| *m == n.name).filter(|_| self.is_built_in_module(&n.name)), self.globals.get(&n.name).copied()) {
                (Some(i), _) => (1, i),
                (None, Some(Sym::Enum(e))) => (2, e),
                (None, Some(Sym::Struct(sid))) => (3, sid),
                (None, None) if crate::builtin_doc::type_group(&n.name).is_some() => (4, BUILTIN_STATIC_TYPES.iter().position(|t| *t == crate::builtin_doc::type_group(&n.name).unwrap()).unwrap_or(0)),
                _ => return,
            }
        } else {
            return;
        };
        let key = (key.0, key.1, self.cur_module);
        if let Some(m) = self.index_static_members.get(&key) {
            ix.borrow_mut().dots.push(crate::index::Dot { at: name.span.lo, members: m.clone() });
            return;
        }
        let mut members = vec![];
        if let Some(m) = self.imported_module(base) {
            let mut items: Vec<(&String, &(Sym, bool, Span))> = self.own_items[m].iter().filter(|(_, v)| v.1).collect();
            items.sort_by_key(|(n, _)| n.to_string());
            members = items.into_iter().filter_map(|(n, v)| self.sym_member(n, v.0)).collect();
        } else if let ast::ExprKind::Name(n) = &base.kind {
            if self.is_built_in_module(&n.name) {
                members = std_module_members(&n.name)
                    .iter()
                    .map(|x| match crate::builtin_doc::get(&format!("{}.{}", n.name, x)) {
                        Some(e) => Member { name: x.to_string(), kind: e.kind, detail: e.sig.clone(), params: e.params.clone(), doc: Some(e.doc.clone()).filter(|d| !d.is_empty()), deprecated: false },
                        None => Member { name: x.to_string(), kind: if x.chars().all(|c| c.is_ascii_uppercase()) { IxKind::Constant } else { IxKind::Function }, detail: format!("{}.{}", n.name, x), params: None, doc: None, deprecated: false },
                    })
                    .collect();
            } else if let Some(g) = crate::builtin_doc::type_group(&n.name).filter(|_| self.lookup_local(&n.name).is_none() && !self.globals.contains_key(&n.name)) {
                members = crate::builtin_doc::members(g, true).into_iter().map(|(x, e)| Member { name: x.to_string(), kind: IxKind::Function, detail: e.sig.clone(), params: e.params.clone(), doc: Some(e.doc.clone()).filter(|d| !d.is_empty()), deprecated: false }).collect();
            } else if self.lookup_local(&n.name).is_none() {
                match self.globals.get(&n.name).copied() {
                    Some(Sym::Enum(e)) => {
                        for (vi, v) in self.enums[e].variants.iter().enumerate() {
                            let fields: Vec<String> = v.fields.iter().map(|f| format!("{}: {}", f.name, self.show(&f.ty))).collect();
                            let detail = if fields.is_empty() { v.name.clone() } else { format!("{}({})", v.name, fields.join(", ")) };
                            let doc = self.enums[e].decl.variants.iter().find(|d| d.name.name == v.name).and_then(|d| d.doc.as_ref()).map(|d| d.text.clone());
                            members.push(Member { name: v.name.clone(), kind: IxKind::Variant, detail, params: if fields.is_empty() { None } else { Some(v.fields.iter().map(|f| f.name.clone()).collect()) }, doc, deprecated: self.is_deprecated(Sym::Variant(e, vi)) });
                        }
                        let mut ms: Vec<(&String, &usize)> = self.enums[e].methods.iter().collect();
                        ms.sort();
                        members.extend(ms.into_iter().filter(|(_, f)| self.static_member(**f)).map(|(n, f)| self.fn_member(n, *f)));
                    }
                    Some(Sym::Struct(sid)) => {
                        let mut ms: Vec<(&String, &usize)> = self.structs[sid].methods.iter().collect();
                        ms.sort();
                        members.extend(ms.into_iter().filter(|(_, f)| self.static_member(**f)).map(|(n, f)| self.fn_member(n, *f)));
                    }
                    _ => return,
                }
            } else {
                return;
            }
        } else {
            return;
        }
        let members = std::sync::Arc::new(members);
        self.index_static_members.insert(key, members.clone());
        ix.borrow_mut().dots.push(crate::index::Dot { at: name.span.lo, members });
    }

    /// The locals of a function or closure that has just been checked.
    fn index_ctx(&mut self, ctx: &Ctx) {
        let Some(ix) = self.index.clone() else { return };
        let mut ix = ix.borrow_mut();
        for (i, l) in ctx.locals.iter().enumerate() {
            if l.name == "_" || l.decl == Span::default() {
                continue;
            }
            let (kw, kind) = match l.kind {
                LocalKind::Param(ParamMode::Mut) => ("mut ", IxKind::Parameter),
                LocalKind::Param(ParamMode::Own) => ("own ", IxKind::Parameter),
                LocalKind::Param(ParamMode::Read) => ("", IxKind::Parameter),
                // `mut x = place`, a `for mut` element or a `mut` binding.
                LocalKind::View | LocalKind::Owning if l.by_ref && l.mutable => ("mut ", IxKind::Variable),
                _ if l.kw.is_some() && l.mutable => ("var ", IxKind::Variable),
                _ => ("const ", IxKind::Variable),
            };
            let ty = self.show(&l.ty);
            let view = if l.by_ref && l.mutable && matches!(l.kind, LocalKind::View | LocalKind::Owning) {
                "  // a mutable view: changes go to the place it names"
            } else if l.kind == LocalKind::View && self.is_owned(&l.ty) {
                "  // a view, not a copy"
            } else {
                ""
            };
            let hover = format!("{}{}: {}{}", kw, l.name, ty, view);
            let captured = matches!(l.kind, LocalKind::Capture(_));
            if !captured {
                ix.uses.push(crate::index::Use { span: l.decl, decl: l.decl, kind, hover: hover.clone(), mutable: l.mutable });
                ix.locals.push(crate::index::Local { name: l.name.clone(), detail: ty.clone(), decl: l.decl, scope: ctx.scope, kind });
                if let Some(t) = self.ty_decl_span(&l.ty) {
                    ix.type_decls.push((l.decl, t));
                }
                if ctx.inferred.contains(&i) && !l.ty.is_poison() {
                    ix.inlays.push((l.decl.hi, format!(": {}", ty)));
                }
            }
            for r in ctx.local_refs.get(i).into_iter().flatten() {
                // A closure records where it is written as a use of what it captures.
                if (r.hi - r.lo) as usize == l.name.len() {
                    ix.uses.push(crate::index::Use { span: *r, decl: l.decl, kind, hover: hover.clone(), mutable: l.mutable });
                }
            }
        }
    }

    /// Once every function is checked: the declared names, their uses, and what each module
    /// can name.
    fn finish_index(&mut self) {
        let Some(ix) = self.index.clone() else { return };
        let describe = |c: &Self, s: Sym| -> Option<(Span, IxKind, String)> {
            Some(match s {
                Sym::Fn(f) => (c.fns[f].span, if c.fns[f].owner.is_some() { IxKind::Method } else { IxKind::Function }, c.signature(f).0),
                Sym::Struct(i) => {
                    let st = &c.structs[i];
                    let fields: Vec<String> = st.fields.iter().map(|f| format!("    {}: {}", f.name, c.show(&f.ty))).collect();
                    (st.span, IxKind::Struct, if fields.is_empty() { format!("struct {}", c.show(&Ty::Struct(i))) } else { format!("struct {} {{\n{}\n}}", c.show(&Ty::Struct(i)), fields.join("\n")) })
                }
                Sym::Enum(i) => {
                    let en = &c.enums[i];
                    let vs: Vec<String> = en
                        .variants
                        .iter()
                        .map(|v| {
                            let fs: Vec<String> = v.fields.iter().map(|f| format!("{}: {}", f.name, c.show(&f.ty))).collect();
                            if fs.is_empty() { format!("    {}", v.name) } else { format!("    {}({})", v.name, fs.join(", ")) }
                        })
                        .collect();
                    (en.span, IxKind::Enum, format!("enum {} {{\n{}\n}}", c.show(&Ty::Enum(i)), vs.join("\n")))
                }
                Sym::Const(i) => {
                    let ty = c.consts[i].value.as_ref().map(|v| c.show(&v.ty)).unwrap_or_default();
                    (c.consts[i].span, IxKind::Constant, if ty.is_empty() { format!("const {}", c.consts[i].name) } else { format!("const {}: {}", c.consts[i].name, ty) })
                }
                Sym::Variant(e, v) => {
                    let var = &c.enums[e].variants[v];
                    let fs: Vec<String> = var.fields.iter().map(|f| format!("{}: {}", f.name, c.show(&f.ty))).collect();
                    (var.span, IxKind::Variant, if fs.is_empty() { format!("{}.{}", c.enums[e].name, var.name) } else { format!("{}.{}({})", c.enums[e].name, var.name, fs.join(", ")) })
                }
                Sym::Field(st, f) => {
                    let fi = &c.structs[st].fields[f];
                    // A generic struct's instances share the fields of its template.
                    let span = c.structs[st].template.as_ref().and_then(|(t, _)| c.structs[*t].fields.get(f)).map(|x| x.span).unwrap_or(fi.span);
                    (span, IxKind::Field, format!("{}.{}: {}", c.structs[st].name, fi.name, c.show(&fi.ty)))
                }
                Sym::Iface(i) => (c.ifaces[i].span, IxKind::Interface, format!("interface {}", c.ifaces[i].name)),
                Sym::TParam(p) => (c.tparams[p as usize].span, IxKind::TypeParameter, c.tparams[p as usize].name.clone()),
                Sym::Module(_) | Sym::Alias(_) => return None,
            })
        };
        let mut out = ix.borrow_mut();
        // Declarations, whether used or not.
        let mut syms: Vec<Sym> = vec![];
        syms.extend((0..self.fns.len()).filter(|f| self.fns[*f].name != "closure" && self.fns[*f].test_name.is_none()).map(Sym::Fn));
        for (i, s) in self.structs.iter().enumerate() {
            if s.template.as_ref().map(|t| t.0 == i).unwrap_or(true) {
                syms.push(Sym::Struct(i));
                syms.extend((0..s.fields.len()).map(|f| Sym::Field(i, f)));
            }
        }
        for (i, e) in self.enums.iter().enumerate() {
            if e.template.as_ref().map(|t| t.0 == i).unwrap_or(true) {
                syms.push(Sym::Enum(i));
                syms.extend((0..e.variants.len()).map(|v| Sym::Variant(i, v)));
            }
        }
        syms.extend((0..self.consts.len()).map(Sym::Const));
        syms.extend((0..self.ifaces.len()).map(Sym::Iface));
        for s in syms {
            if let Some((decl, kind, hover)) = describe(self, s) {
                if decl != Span::default() {
                    out.uses.push(crate::index::Use { span: decl, decl, kind, hover, mutable: false });
                    let ty = match s {
                        Sym::Fn(f) => self.ty_decl_span(&self.fns[f].ret),
                        Sym::Field(st, f) => self.ty_decl_span(&self.structs[st].fields[f].ty),
                        Sym::Const(i) => self.consts[i].value.as_ref().and_then(|v| self.ty_decl_span(&v.ty)),
                        Sym::Variant(e, _) => self.ty_decl_span(&Ty::Enum(e)),
                        _ => None,
                    };
                    if let Some(t) = ty {
                        out.type_decls.push((decl, t));
                    }
                }
            }
        }
        // The methods of interfaces, and their calls through a type parameter or `any`.
        let iface_method = |c: &Self, i: usize, mi: usize| {
            let m = &c.ifaces[i].methods[mi];
            let sig = c.describe_sig(&m.name, m.self_mode, &m.params.iter().map(|p| (p.1, p.2.clone())).collect::<Vec<_>>(), &m.ret);
            let sig = sig.replacen("fn ", &format!("fn {}.", c.ifaces[i].name), 1);
            (m.span, format!("{}{}", if m.is_async { "async " } else { "" }, sig))
        };
        for i in 0..self.ifaces.len() {
            for mi in 0..self.ifaces[i].methods.len() {
                let (decl, hover) = iface_method(self, i, mi);
                if decl != Span::default() {
                    out.uses.push(crate::index::Use { span: decl, decl, kind: IxKind::Method, hover, mutable: false });
                }
            }
        }
        for (i, mi, span) in std::mem::take(&mut self.index_iface_refs) {
            let (decl, hover) = iface_method(self, i, mi);
            if decl != Span::default() {
                out.uses.push(crate::index::Use { span, decl, kind: IxKind::Method, hover, mutable: false });
            }
        }
        // The types that implement each interface, and the methods that implement its methods.
        let types = self.structs.iter().enumerate().filter(|(i, s)| s.template.as_ref().map(|t| t.0 == *i).unwrap_or(true)).map(|(_, s)| (s.span, &s.implements, &s.methods));
        let types = types.chain(self.enums.iter().enumerate().filter(|(i, e)| e.template.as_ref().map(|t| t.0 == *i).unwrap_or(true)).map(|(_, e)| (e.span, &e.implements, &e.methods)));
        for (span, implements, methods) in types {
            for i in implements {
                out.impls.push((self.ifaces[*i].span, span));
                for m in &self.ifaces[*i].methods {
                    if let Some(f) = methods.get(&m.name) {
                        out.impls.push((m.span, self.fns[*f].span));
                    }
                }
            }
        }
        // An instance of a generic struct or enum is declared where its template is.
        let home = |c: &Self, s: Sym| match s {
            Sym::Struct(i) => Sym::Struct(c.structs[i].template.as_ref().map(|t| t.0).unwrap_or(i)),
            Sym::Enum(i) => Sym::Enum(c.enums[i].template.as_ref().map(|t| t.0).unwrap_or(i)),
            Sym::Variant(e, v) => Sym::Variant(c.enums[e].template.as_ref().map(|t| t.0).unwrap_or(e), v),
            other => other,
        };
        // A name used many times is described once.
        let mut described: HashMap<Sym, Option<(Span, IxKind, String)>> = HashMap::new();
        for (s, span) in std::mem::take(&mut self.index_refs) {
            for k in [s, home(self, s)] {
                if !described.contains_key(&k) {
                    // Hover shows `@deprecated(...)` and `@experimental` above the declaration.
                    let marks = self.stability_marks(k);
                    described.insert(k, describe(self, k).map(|(sp, kind, text)| (sp, kind, format!("{}{}", marks, text))));
                }
            }
            let Some((_, kind, hover)) = &described[&s] else { continue };
            let Some((decl, _, _)) = &described[&home(self, s)] else { continue };
            if *decl != Span::default() {
                out.uses.push(crate::index::Use { span, decl: *decl, kind: *kind, hover: hover.clone(), mutable: false });
            }
        }
        // Built-ins are declared in the documentation file the language server adds.
        if let Some(file) = self.src.files.iter().find(|f| f.path == crate::builtin_doc::PATH) {
            let decl = |e: &crate::builtin_doc::Entry| Span::new(file.base + e.at, file.base + e.at + e.len);
            for e in crate::builtin_doc::entries().values() {
                out.uses.push(crate::index::Use { span: decl(e), decl: decl(e), kind: e.kind, hover: e.sig.clone(), mutable: false });
            }
            for (key, span) in std::mem::take(&mut self.index_builtin_refs) {
                let e = crate::builtin_doc::get(&key).unwrap();
                out.uses.push(crate::index::Use { span, decl: decl(e), kind: e.kind, hover: e.sig.clone(), mutable: false });
            }
        }
        out.uses.sort_by_key(|u| (u.span.lo, u.span.hi));
        out.uses.dedup_by(|a, b| a.span == b.span && a.decl == b.decl);
        // What each module can name without a dot.
        let n = self.module_names.len().max(1);
        for m in 0..n {
            let prev = self.enter(m);
            let mut names: Vec<(String, Sym)> = self.globals.iter().map(|(k, v)| (k.clone(), *v)).collect();
            names.extend(self.imports.keys().map(|k| (k.clone(), Sym::Module(0))));
            names.sort_by(|a, b| a.0.cmp(&b.0));
            names.dedup_by(|a, b| a.0 == b.0);
            let members = names.into_iter().filter(|(k, _)| !k.contains(' ')).filter_map(|(k, v)| self.sym_member(&k, v)).collect();
            out.globals.push(members);
            self.enter(prev);
        }
    }
}

/// The C name of a struct or enum: its module's prefix and its name. A name of the program's
/// own module has no prefix, so one that C's headers may already use is given one: a name with
/// no lower-case letter, as C's macros and some of its types are written (`FILE`, `DIR`, `NULL`,
/// `EOF`, `TRUE`, `EINVAL`), or one that does not start with a capital, as its other types and
/// its functions are (`stat`, `tm`). `struct FILE` was `typedef struct FILE FILE;`, which the C
/// compiler refused.
fn type_c_name(prefix: &str, name: &str) -> String {
    let like_c = !name.chars().any(|c| c.is_ascii_lowercase()) || !name.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    if prefix.is_empty() && like_c {
        return format!("uni_T_{}", name);
    }
    format!("{}{}", prefix, name)
}

/// The name in Uni of a type written as another language names it.
fn foreign_type(n: &str) -> Option<&'static str> {
    Some(match n {
        "int" | "long" | "integer" | "Int" | "Integer" | "Long" | "isize" | "int64" | "int64_t" | "Int64" | "ssize_t" => "i64",
        "int32" | "int32_t" | "Int32" => "i32",
        "int16" | "int16_t" | "Int16" | "short" => "i16",
        "int8" | "int8_t" | "Int8" => "i8",
        "uint" | "usize" | "uint64" | "uint64_t" | "UInt64" | "UInt" | "size_t" => "u64",
        "uint32" | "uint32_t" | "UInt32" => "u32",
        "uint16" | "uint16_t" | "UInt16" => "u16",
        "byte" | "uint8" | "uint8_t" | "UInt8" | "Byte" => "u8",
        "float" | "double" | "number" | "Float" | "Double" | "Number" | "float64" | "Float64" | "real" => "f64",
        "float32" | "Float32" => "f32",
        "boolean" | "Bool" | "Boolean" => "bool",
        "string" | "Str" | "NSString" => "String",
        "Vec" | "Array" | "ArrayList" | "list" | "vector" | "Vector" | "Slice" => "List",
        "HashMap" | "Dict" | "dict" | "map" | "Dictionary" | "BTreeMap" | "Hashtable" | "Object" | "Record" => "Map",
        "HashSet" | "set" | "BTreeSet" => "Set",
        "Option" | "Optional" | "Maybe" | "Nullable" => "?",
        "unit" | "Unit" | "Void" | "None" | "never" | "Never" => "void",
        "rune" | "Char" | "Character" => "char",
        _ => return None,
    })
}
