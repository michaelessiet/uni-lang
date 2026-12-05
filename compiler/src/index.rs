//! What the checker knows about each place in the source, kept for editors: which
//! declaration a name refers to, its type, what may follow a dot, and the like. The language
//! server answers hover, go to definition, references, rename, completion, signature help,
//! inlay hints and semantic tokens from it.

use crate::source::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Variable,
    Parameter,
    Function,
    Method,
    Struct,
    Enum,
    Variant,
    Field,
    Constant,
    Interface,
    TypeParameter,
    Module,
}

/// A name in the source: a declaration, or a use of one.
#[derive(Clone, Debug)]
pub struct Use {
    pub span: Span,
    /// The name where it is declared; equal to `span` at the declaration itself.
    pub decl: Span,
    pub kind: Kind,
    /// What hovering shows, as Uni code: `fn area(c: Circle): f64`, `const total: i64`.
    pub hover: String,
    /// A variable that can be assigned to (`var`, or a `mut` parameter).
    pub mutable: bool,
}

/// Something that may be written after a dot, or as a name.
#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub kind: Kind,
    /// Its type or signature.
    pub detail: String,
    /// For a function: its parameters' names, to fill in as a snippet.
    pub params: Option<Vec<String>>,
    /// Its documentation comment, as Markdown.
    pub doc: Option<String>,
    /// Marked `@deprecated`: editors strike it through.
    pub deprecated: bool,
}

/// A place where a name follows a dot, with what could stand there.
#[derive(Clone, Debug)]
pub struct Dot {
    /// Where the name after the dot starts.
    pub at: u32,
    /// Shared by every dot after a value of one type.
    pub members: std::sync::Arc<Vec<Member>>,
}

/// A name from the imported C headers: the language server ties it to where the header
/// declares it, which is not among the program's files.
#[derive(Clone, Debug)]
pub struct CUse {
    pub span: Span,
    pub name: String,
    pub kind: Kind,
    /// As Uni sees it: `fn c.strlen(s: *u8): u64`.
    pub hover: String,
}

/// A local variable or parameter, for completion inside its function.
#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub detail: String,
    pub decl: Span,
    /// The function or closure body it belongs to.
    pub scope: Span,
    pub kind: Kind,
}

#[derive(Default, Debug)]
pub struct Index {
    pub uses: Vec<Use>,
    pub dots: Vec<Dot>,
    pub locals: Vec<Local>,
    /// The names each module can use without a dot, by module index.
    pub globals: Vec<Vec<Member>>,
    /// Types the compiler worked out, shown after the name: (offset, `: i64`).
    pub inlays: Vec<(u32, String)>,
    /// For go to type definition: (where a name is declared, where its type is declared).
    /// The type of a function is what it returns; a list or optional leads to its element.
    pub type_decls: Vec<(Span, Span)>,
    /// For go to implementation: (an interface or one of its methods, a type or method that
    /// implements it).
    pub impls: Vec<(Span, Span)>,
    pub c_uses: Vec<CUse>,
    /// What the imported C headers declare, when the program imports any.
    pub c_catalog: Option<std::sync::Arc<crate::c_catalog::Catalog>>,
}

impl Index {
    /// The name at an offset, if any; a declaration wins over a use at the same place.
    pub fn at(&self, offset: u32) -> Option<&Use> {
        self.uses.iter().filter(|u| u.span.lo <= offset && offset <= u.span.hi).min_by_key(|u| (u.span.hi - u.span.lo, u.span != u.decl))
    }

    /// Where the type of what is declared at `decl` is declared.
    pub fn type_decl(&self, decl: Span) -> Option<Span> {
        self.type_decls.iter().find(|(d, _)| *d == decl).map(|(_, t)| *t)
    }

    /// Every place that names what is declared at `decl`, the declaration included.
    pub fn references(&self, decl: Span) -> Vec<Span> {
        let mut out: Vec<Span> = self.uses.iter().filter(|u| u.decl == decl).map(|u| u.span).collect();
        out.sort_by_key(|s| s.lo);
        out.dedup();
        out
    }
}
