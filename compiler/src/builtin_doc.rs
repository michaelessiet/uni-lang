//! The documented declarations of the built-in functions, types and modules (`lsp/builtin.uni`),
//! for editors. The language server adds the file to the program it checks, so a use of
//! `print`, `text.bytes()` or `math.sqrt` refers to a declaration there like any other: hover
//! shows it with its `///` comment, and go to definition opens it.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::index::Kind;

/// The file's name among the program's files; the server writes a copy out to open.
pub const PATH: &str = "<std>/builtin.uni";
pub const TEXT: &str = include_str!("lsp/builtin.uni");

pub struct Entry {
    /// Where the name is declared, as a byte offset into `TEXT`.
    pub at: usize,
    pub len: usize,
    pub kind: Kind,
    /// What hovering shows: `fn str.bytes(): iterator of u8`, `const math.PI: f64`.
    pub sig: String,
    /// Its `///` comment, as Markdown.
    pub doc: String,
    /// For a function: its parameters' names.
    pub params: Option<Vec<String>>,
    /// Called on the type, as `String.new()`, rather than on a value.
    pub is_static: bool,
}

/// Every entry by its key: `print`, `type i32`, `module math`, `str.bytes`, `math.sqrt`.
pub fn entries() -> &'static HashMap<String, Entry> {
    static ENTRIES: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| parse(TEXT))
}

pub fn get(key: &str) -> Option<&'static Entry> {
    entries().get(key)
}

/// The entries of a type's or module's block, in the order they are written.
pub fn members(owner: &str, is_static: bool) -> Vec<(&'static str, &'static Entry)> {
    let prefix = format!("{}.", owner);
    let mut out: Vec<(&str, &Entry)> = entries().iter().filter(|(k, e)| e.is_static == is_static && k.starts_with(&prefix)).map(|(k, e)| (&k[prefix.len()..], e)).collect();
    out.sort_by_key(|(_, e)| e.at);
    out
}

/// The blocks whose methods a value of this type has, most specific first: a `String` has its
/// own and those of `str`.
pub fn groups(t: &crate::types::Ty) -> &'static [&'static str] {
    use crate::types::Ty;
    match t {
        Ty::Str => &["str"],
        Ty::String => &["String", "str"],
        Ty::CString => &["CString"],
        Ty::List(_) => &["List"],
        Ty::Slice(_) | Ty::Array(..) => &["slice"],
        Ty::Map(..) => &["Map"],
        Ty::Set(_) => &["Set"],
        Ty::Iter(_) => &["iterator"],
        Ty::Option(_) => &["Option"],
        Ty::Result(..) => &["Result"],
        Ty::Error => &["Error"],
        Ty::Boxed(_) => &["Box"],
        Ty::Weak(..) => &["weak"],
        Ty::Arena => &["Arena"],
        Ty::Task(_) => &["Task"],
        Ty::Mutex(_) => &["Mutex"],
        Ty::RwLock(_) => &["RwLock"],
        Ty::Atomic(_) => &["Atomic"],
        Ty::Channel(_) => &["Channel"],
        Ty::Int(_) => &["integer"],
        Ty::F32 | Ty::F64 => &["float"],
        _ => &[],
    }
}

/// The entry for `name` after a value of type `t`, or after the type itself when `is_static`.
pub fn member(t: &crate::types::Ty, name: &str, is_static: bool) -> Option<(String, &'static Entry)> {
    groups(t).iter().map(|g| format!("{}.{}", g, name)).find_map(|k| get(&k).filter(|e| e.is_static == is_static).map(|e| (k, e)))
}

/// The block of static functions written after a type's name, as in `String.new()`.
pub fn type_group(name: &str) -> Option<&'static str> {
    Some(match name {
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => "integer",
        "f32" | "f64" => "float",
        "String" => "String",
        "List" => "List",
        "Map" => "Map",
        "Set" => "Set",
        "Box" => "Box",
        "Arena" => "Arena",
        "Mutex" => "Mutex",
        "RwLock" => "RwLock",
        "Atomic" => "Atomic",
        "Channel" => "Channel",
        _ => return None,
    })
}

fn ident_len(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len())
}

/// The parameters of a signature, `fn f(a: A, b: fn(T, T): bool): R`, as written.
pub fn split_params(sig: &str) -> Vec<&str> {
    let Some(open) = sig.find('(') else { return vec![] };
    let mut out = vec![];
    let mut depth = 0;
    let mut start = open + 1;
    for (i, c) in sig.char_indices().skip_while(|(i, _)| *i <= open) {
        match c {
            '(' | '<' | '[' => depth += 1,
            '>' if sig[..i].ends_with('-') => {}
            ')' | '>' | ']' if depth > 0 => depth -= 1,
            ')' => {
                if !sig[start..i].trim().is_empty() {
                    out.push(sig[start..i].trim());
                }
                return out;
            }
            ',' if depth == 0 => {
                out.push(sig[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

fn parse(text: &str) -> HashMap<String, Entry> {
    let mut out = HashMap::new();
    // The block being read: (its key's prefix, how its name is shown, whether it is a module).
    let mut block: Option<(String, String, bool)> = None;
    let mut is_static = false;
    let mut doc: Vec<&str> = vec![];
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line_at = offset;
        offset += raw.len();
        let indent = raw.len() - raw.trim_start().len();
        let line = raw.trim();
        if let Some(d) = crate::parser::doc_line(raw, "///") {
            doc.push(d);
            continue;
        }
        if line.is_empty() || line.starts_with("//") {
            doc.clear();
            continue;
        }
        if line == "}" {
            block = None;
            is_static = false;
            doc.clear();
            continue;
        }
        if line == "static:" {
            is_static = true;
            continue;
        }
        let words = line.trim_end_matches('{').trim_end();
        let (prefix, rest) = ["unsafe fn ", "fn ", "const ", "type ", "module "].iter().find_map(|p| words.strip_prefix(p).map(|r| (*p, r))).unwrap_or(("", words));
        let len = ident_len(rest);
        if len == 0 {
            doc.clear();
            continue;
        }
        let name = &rest[..len];
        let at = line_at + indent + prefix.len();
        let params = prefix.ends_with("fn ").then(|| split_params(rest).into_iter().map(|p| p[..ident_len(p)].to_string()).collect());
        let entry = |key: String, kind: Kind, sig: String, out: &mut HashMap<String, Entry>, is_static: bool, doc: &[&str], params: Option<Vec<String>>| {
            out.insert(key, Entry { at, len, kind, sig, doc: doc.join("\n").trim().to_string(), params, is_static });
        };
        match &block {
            None => {
                let kind = match prefix {
                    "type " => Kind::Struct,
                    "module " => Kind::Module,
                    "const " => Kind::Constant,
                    _ => Kind::Function,
                };
                let key = match prefix {
                    "type " | "module " => format!("{}{}", prefix, name),
                    _ => name.to_string(),
                };
                entry(key, kind, words.to_string(), &mut out, false, &doc, params);
                if raw.trim_end().ends_with('{') {
                    block = Some((name.to_string(), rest.to_string(), prefix == "module "));
                    is_static = false;
                }
            }
            Some((owner, shown, is_module)) => {
                let kind = match prefix {
                    "const " => Kind::Constant,
                    "" => Kind::Field,
                    _ if *is_module => Kind::Function,
                    _ => Kind::Method,
                };
                // `fn push(text: str)` in `String` shows as `fn String.push(text: str)`.
                let sig = format!("{}{}.{}", prefix, shown, rest);
                entry(format!("{}.{}", owner, name), kind, sig, &mut out, is_static || *is_module, &doc, params);
            }
        }
        doc.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_point_at_their_declarations() {
        for (key, e) in entries() {
            let name = key.rsplit(['.', ' ']).next().unwrap();
            assert_eq!(&TEXT[e.at..e.at + e.len], name, "{}", key);
        }
    }

    #[test]
    fn reads_signatures_and_docs() {
        let p = get("print").unwrap();
        assert_eq!(p.sig, "fn print(value)");
        assert!(p.doc.starts_with("Writes a value and a newline"));
        assert_eq!(get("str.bytes").unwrap().sig, "fn str.bytes(): iterator of u8");
        assert_eq!(get("List.push").unwrap().sig, "fn List<T>.push(value: T)");
        assert_eq!(get("str.len").unwrap().sig, "str.len: i64");
        let new = get("String.new").unwrap();
        assert!(new.is_static && new.sig == "fn String.new(): String");
        assert!(!get("String.push").unwrap().is_static);
        assert_eq!(get("math.PI").unwrap().sig, "const math.PI: f64");
        assert_eq!(get("math.atan2").unwrap().params.as_deref(), Some(&["y".to_string(), "x".to_string()][..]));
        assert_eq!(get("List.sort_by").unwrap().params.as_deref(), Some(&["less".to_string()][..]));
        assert_eq!(split_params("fn f(a: Map<K, V>, b: fn(T, T): bool): R"), vec!["a: Map<K, V>", "b: fn(T, T): bool"]);
        assert!(get("type i32").unwrap().doc.contains("C's `int`"));
        assert_eq!(get("module math").unwrap().kind, Kind::Module);
        assert_eq!(get("str.get_unchecked").unwrap().sig, "unsafe fn str.get_unchecked(index: i64): u8");
    }
}
