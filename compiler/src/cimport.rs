//! `import c "header.h"`: reads the declarations a program uses from clang's own parse of
//! the headers (SPEC.md section 14), so signatures and constant types are exactly what the
//! C compiler sees.
//!
//! Every name the program writes after the C namespace is probed in one small C file:
//! `__auto_type uni_probe_v_NAME = (NAME);` gives the type of a function (as a pointer to
//! it) or of a constant macro, and `NAME *uni_probe_t_NAME;` tells that `NAME` is a type.
//! `clang -ast-dump` prints the type of each probe as the header writes it, which is then
//! mapped to Uni through the typedefs the dump lists. The dump also lists every struct and
//! union the headers define, with their fields, so that they can be used by value.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use crate::types::{IntKind, Ty};

#[derive(Clone, Debug)]
pub enum CItem {
    Func { params: Vec<Ty>, ret: Ty, variadic: bool },
    Value(Ty),
    Type(Ty),
}

/// A struct or union the headers define: its fields in order, each with its type or why Uni
/// cannot reach it.
#[derive(Clone, Debug, Default)]
pub struct CRecord {
    pub fields: Vec<(String, Result<Ty, String>)>,
}

/// What the headers say about each name the program uses (an item, or why it cannot be
/// used), and every struct and union they define, by the C spelling `Ty::CNamed` holds.
#[derive(Clone, Debug, Default)]
pub struct Probed {
    pub items: HashMap<String, Result<CItem, String>>,
    pub records: HashMap<String, CRecord>,
    /// For each function, the C spelling (`R (*)(A, B)`) of each parameter that is a function
    /// pointer: a Uni function given there is called through a C function of exactly that type.
    pub fn_params: HashMap<String, Vec<Option<String>>>,
}

/// The compiler used to read headers: `$UNI_CC` if it is clang, otherwise `clang`.
fn clang() -> String {
    if let Ok(cc) = std::env::var("UNI_CC") {
        if cc.contains("clang") {
            return cc;
        }
    }
    "clang".to_string()
}

pub fn probe(headers: &[String], names: &[String], include_dir: &Path) -> Result<Probed, String> {
    let mut values: Vec<String> = names.to_vec();
    let mut types: Vec<String> = vec![];
    let mut out = Probed::default();
    let dir = std::env::temp_dir().join(format!("uni-probe-{}-{}", std::process::id(), names.len()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("probe.c");
    let result = (|| {
        // A name that is not a value is tried as a type; one that is neither is missing.
        for _round in 0..3 {
            let mut src = String::new();
            for h in headers {
                src.push_str(&format!("#include \"{}\"\n", h));
            }
            // Inside a function, so a probe of a variable such as `stdout` needs no constant.
            src.push_str("void uni_probe_fn(void) {\n");
            let first = headers.len() + 2;
            let mut lines: Vec<(String, bool)> = vec![];
            for v in &values {
                src.push_str(&format!("__auto_type uni_probe_v_{} = ({});\n", v, v));
                lines.push((v.clone(), true));
            }
            for t in &types {
                src.push_str(&format!("{} *uni_probe_t_{};\n", t, t));
                lines.push((t.clone(), false));
            }
            src.push_str("}\n");
            std::fs::write(&file, &src).map_err(|e| format!("cannot write {}: {}", file.display(), e))?;
            let mut cmd = Command::new(clang());
            cmd.args(["-x", "c", "-std=gnu11", "-fsyntax-only", "-w", "-ferror-limit=0"]);
            cmd.arg(format!("-I{}", include_dir.display()));
            if let Ok(extra) = std::env::var("UNI_CFLAGS") {
                cmd.args(extra.split_whitespace().filter(|f| f.starts_with("-I") || f.starts_with("-D") || f.starts_with("-isystem")));
            }
            cmd.args(["-Xclang", "-ast-dump"]);
            cmd.arg(&file);
            let o = cmd.output().map_err(|e| format!("reading C headers needs clang, which could not be run: {}", e))?;
            let stderr = String::from_utf8_lossy(&o.stderr);
            let probe_name = file.display().to_string();
            let mut failed: Vec<usize> = vec![];
            for l in stderr.lines() {
                if !l.contains("error:") {
                    continue;
                }
                match l.strip_prefix(&format!("{}:", probe_name)).and_then(|r| r.split(':').next()).and_then(|n| n.parse::<usize>().ok()) {
                    Some(line) if line >= first => failed.push(line - first),
                    _ => {
                        let msg = l.split("error:").nth(1).unwrap_or(l).trim();
                        return Err(format!("the C headers could not be read: {}", msg));
                    }
                }
            }
            if failed.is_empty() {
                parse_dump(&String::from_utf8_lossy(&o.stdout), &mut out);
                return Ok(());
            }
            failed.sort();
            failed.dedup();
            let mut next_values = vec![];
            let mut next_types = types.clone();
            for (i, (name, is_value)) in lines.iter().enumerate() {
                if failed.contains(&i) {
                    if *is_value {
                        next_types.push(name.clone());
                    } else {
                        next_types.retain(|t| t != name);
                        out.items.insert(name.clone(), Err("not declared by the imported headers (function-like macros are not imported; declare the function with `extern fn`)".into()));
                    }
                } else if *is_value {
                    next_values.push(name.clone());
                }
            }
            values = next_values;
            types = next_types;
        }
        Err("the C headers could not be read".to_string())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|_| out)
}

/// The column a dump line's node starts at: its depth in the tree.
fn node_col(line: &str) -> usize {
    line.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(0)
}

/// The name a declaration line gives before its first quoted type: `col:33 origin 'double'`.
fn decl_name(line: &str) -> Option<&str> {
    let q = line.find('\'')?;
    line[..q].split_whitespace().last()
}

/// The first quoted type of a dump line, as written (the sugared form): `'CGFloat':'double'`
/// gives `CGFloat`.
fn written_type(line: &str) -> Option<&str> {
    let q = line.find('\'')?;
    line[q..].split('\'').nth(1)
}

/// What the dump says about structs, unions and typedefs.
#[derive(Default)]
struct Decls {
    /// Typedef name to its type as written and, when that type is a struct or union itself
    /// (not a pointer to one), the record's key.
    typedefs: HashMap<String, (String, Option<String>)>,
    /// A record's key (`struct tag`, `union tag`, or `anon ADDRESS`) to, once a definition is
    /// seen, its fields' names and types as written; a field Uni cannot reach (a bit-field)
    /// has the reason instead.
    records: HashMap<String, Option<RawFields>>,
    /// The record keys by the addresses clang gives their declarations.
    by_addr: HashMap<String, String>,
    /// The name each record goes by, in C and as `c.NAME`.
    names: HashMap<String, String>,
}

type RawFields = Vec<(String, Result<String, String>)>;

/// Picks the probe declarations, structs, unions and typedefs out of clang's AST dump.
fn parse_dump(dump: &str, out: &mut Probed) {
    let lines: Vec<&str> = dump.lines().collect();
    let mut d = Decls::default();
    for (i, line) in lines.iter().enumerate() {
        let col = node_col(line);
        let node = &line[col..];
        if !node.starts_with("RecordDecl ") {
            continue;
        }
        // `RecordDecl 0xADDR <range> col:16 struct CGRect definition`
        let words: Vec<&str> = node.split_whitespace().collect();
        let addr = words.get(1).copied().unwrap_or("").to_string();
        let Some(k) = words.iter().rposition(|w| *w == "struct" || *w == "union") else { continue };
        let defined = words.last() == Some(&"definition");
        let tag = words.get(k + 1).filter(|w| **w != "definition");
        let key = match tag {
            Some(t) => format!("{} {}", words[k], t),
            None => format!("anon {}", addr),
        };
        d.by_addr.insert(addr, key.clone());
        let entry = d.records.entry(key).or_insert(None);
        if !defined || entry.is_some() {
            continue;
        }
        let mut fields = vec![];
        let mut j = i + 1;
        while j < lines.len() && node_col(lines[j]) > col {
            let fc = node_col(lines[j]);
            let fnode = &lines[j][fc..];
            if fc == col + 2 && fnode.starts_with("FieldDecl ") && !fnode.contains(" implicit ") {
                let name = decl_name(fnode).unwrap_or("").to_string();
                let ty = written_type(fnode).unwrap_or("").to_string();
                // A bit-field's width follows it, one level down.
                let bits = lines.get(j + 1).map(|n| node_col(n) > fc && n.contains("ConstantExpr")).unwrap_or(false);
                fields.push((name, if bits { Err("a bit-field, which Uni cannot reach".to_string()) } else { Ok(ty) }));
            }
            j += 1;
        }
        *entry = Some(fields);
    }
    for (i, line) in lines.iter().enumerate() {
        let col = node_col(line);
        let node = &line[col..];
        if !node.starts_with("TypedefDecl ") {
            continue;
        }
        let (Some(name), Some(written)) = (decl_name(node), written_type(node)) else { continue };
        let mut record = None;
        if !written.contains(['*', '[', '(', '^']) {
            let mut j = i + 1;
            while j < lines.len() && node_col(lines[j]) > col {
                let n = &lines[j][node_col(lines[j])..];
                if let Some(rest) = n.strip_prefix("Record ") {
                    record = rest.split_whitespace().next().and_then(|a| d.by_addr.get(a)).cloned();
                    break;
                }
                j += 1;
            }
        }
        d.typedefs.insert(name.to_string(), (written.to_string(), record));
    }
    // Each record goes by a typedef of it where there is one: one named as its tag, then one
    // that does not start with `_`, then any. Otherwise by `struct tag`.
    let mut aliases: Vec<(&String, &String)> = d.typedefs.iter().filter_map(|(n, (_, r))| r.as_ref().map(|r| (n, r))).collect();
    aliases.sort();
    let mut names = HashMap::new();
    for key in d.records.keys() {
        let tag = key.split_once(' ').map(|(_, t)| t).unwrap_or("");
        let typedefs: Vec<&String> = aliases.iter().filter(|(_, r)| *r == key).map(|(n, _)| *n).collect();
        let pick = typedefs.iter().find(|n| n.as_str() == tag).or_else(|| typedefs.iter().find(|n| !n.starts_with('_'))).or_else(|| typedefs.first());
        match pick {
            Some(n) => {
                names.insert(key.clone(), n.to_string());
            }
            None if !key.starts_with("anon ") => {
                names.insert(key.clone(), key.clone());
            }
            None => {}
        }
    }
    d.names = names;
    for (key, fields) in &d.records {
        let (Some(name), Some(fields)) = (d.names.get(key), fields) else { continue };
        let fields = fields
            .iter()
            .map(|(n, t)| {
                let ty = match t {
                    Ok(t) if t.contains('[') && !t.contains('(') => Err("an array, which Uni cannot reach inside a C struct yet".to_string()),
                    Ok(t) => d.c_type(t, 0).and_then(|ty| d.by_value(ty)),
                    Err(e) => Err(e.clone()),
                };
                (n.clone(), ty)
            })
            .collect();
        out.records.insert(name.clone(), CRecord { fields });
    }
    for line in &lines {
        let Some(at) = line.find("uni_probe_") else { continue };
        if !line.trim_start().starts_with("VarDecl") && !line.contains("-VarDecl") {
            continue;
        }
        let rest = &line[at + "uni_probe_".len()..];
        let (kind, rest) = rest.split_at(1);
        let rest = &rest[1..];
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let Some(ty) = written_type(rest) else { continue };
        if kind == "v" {
            if let Some(Ok((_, args))) = fn_ptr_parts(ty) {
                out.fn_params.insert(name.clone(), args.iter().map(|a| d.fn_ptr_spelling(a, 0)).collect());
            }
        }
        let item = if kind == "v" {
            match d.fn_ptr(ty, 0) {
                Some(Ok((params, ret, variadic))) => {
                    let checked: Result<Vec<Ty>, String> = params.into_iter().map(|t| d.by_value(t)).collect();
                    checked.and_then(|params| Ok(CItem::Func { params, ret: d.by_value(ret)?, variadic }))
                }
                Some(Err(e)) => Err(e),
                None => d.c_type(ty, 0).and_then(|t| d.by_value(t)).map(CItem::Value),
            }
        } else {
            // `T *uni_probe_t_T`: the type is a pointer to the named type.
            match d.c_type(ty, 0) {
                Ok(Ty::Ptr(inner)) => Ok(CItem::Type(*inner)),
                Ok(other) => Ok(CItem::Type(other)),
                Err(e) => Err(e),
            }
        };
        out.items.insert(name, item);
    }
}

/// `R (*)(A, B)`, a pointer to a function, as the C spelling of its result and of each
/// parameter (`...` for the variadic part; none for `(void)`). `None` if the type is not a
/// pointer to a function; an error if it is one Uni cannot read.
pub fn fn_ptr_parts(t: &str) -> Option<Result<(String, Vec<String>), String>> {
    let at = t.find("(*")?;
    let mut depth = 0;
    let mut close = None;
    for (i, ch) in t[at..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(at + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else { return Some(Err(format!("has a type Uni cannot read: `{}`", t))) };
    if t[at + 1..close].trim() != "*" {
        return Some(Err(format!("uses `{}`, which Uni cannot express", t)));
    }
    let args = t[close + 1..].trim();
    let Some(inner) = args.strip_prefix('(').and_then(|a| a.strip_suffix(')')) else { return Some(Err(format!("has a type Uni cannot read: `{}`", t))) };
    let mut params: Vec<String> = split_args(inner).iter().map(|p| p.trim().to_string()).collect();
    if params.len() == 1 && params[0] == "void" {
        params.clear();
    }
    Some(Ok((t[..at].trim().to_string(), params)))
}

/// A C argument list without its parentheses, split at the commas outside parentheses.
fn split_args(inner: &str) -> Vec<String> {
    let mut depth = 0;
    let mut cur = String::new();
    let mut parts = vec![];
    for ch in inner.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    parts
}

impl Decls {
    /// A struct passed or returned by value must be one the headers define: C cannot copy one
    /// it only knows by name.
    fn by_value(&self, t: Ty) -> Result<Ty, String> {
        match &t {
            Ty::CNamed(n) if !self.defined(n) => Err(format!("passes `{}` by value, but the headers only declare it", crate::types::c_display(n))),
            Ty::CFn(ps, r) => {
                for p in ps.iter().chain([&**r]) {
                    self.by_value(p.clone())?;
                }
                Ok(t)
            }
            _ => Ok(t),
        }
    }

    fn defined(&self, spelling: &str) -> bool {
        self.names.iter().any(|(k, n)| n == spelling && self.records.get(k).map(|r| r.is_some()).unwrap_or(false))
    }

    /// `R (*)(A, B)`, a pointer to a function: its parameters, its result and whether it is
    /// variadic. `None` if the type is not a pointer to a function.
    fn fn_ptr(&self, t: &str, level: u32) -> Option<Result<(Vec<Ty>, Ty, bool), String>> {
        let parts = fn_ptr_parts(t)?;
        Some((|| {
            let (ret_text, args) = parts?;
            if ret_text.contains('(') {
                return Err("returns a function pointer, which Uni cannot express".to_string());
            }
            let ret = self.c_type(&ret_text, level + 1)?;
            let mut params = vec![];
            let mut variadic = false;
            for p in args {
                if p == "..." {
                    variadic = true;
                } else {
                    params.push(self.c_type(&p, level + 1)?);
                }
            }
            Ok((params, ret, variadic))
        })())
    }

    /// The spelling of a function pointer type as `R (*)(A, B)`, through its typedefs, so that a
    /// function of exactly that type can be written; `None` if it is not one.
    fn fn_ptr_spelling(&self, t: &str, level: u32) -> Option<String> {
        let t = t.trim();
        if t.contains("(*") {
            return Some(t.to_string());
        }
        let base: Vec<&str> = t.split_whitespace().filter(|w| !matches!(*w, "const" | "volatile")).collect();
        match (base.as_slice(), level < 16) {
            ([name], true) => self.typedefs.get(*name).and_then(|(under, _)| self.fn_ptr_spelling(under, level + 1)),
            _ => None,
        }
    }

    /// Maps a C type to Uni, following the table in SPEC.md section 14.
    fn c_type(&self, t: &str, level: u32) -> Result<Ty, String> {
        let t = t.trim();
        if level > 16 {
            return Err(format!("uses the C type `{}`, which Uni cannot express", t));
        }
        if let Some(f) = self.fn_ptr(t, level) {
            let (params, ret, variadic) = f?;
            if variadic {
                return Err(format!("uses `{}`, a pointer to a variadic function, which Uni cannot express", t));
            }
            return Ok(Ty::CFn(params, Box::new(ret)));
        }
        if let Some(open) = t.find('[') {
            // Arrays decay to pointers wherever they are used.
            return self.c_type(&t[..open], level).map(|e| Ty::Ptr(Box::new(e)));
        }
        let mut depth = 0;
        let mut words: Vec<&str> = vec![];
        let spaced = t.replace('*', " * ");
        for w in spaced.split_whitespace() {
            match w {
                "*" => depth += 1,
                "const" | "volatile" | "restrict" | "__restrict" | "__restrict__" | "_Nonnull" | "_Nullable" | "__unaligned" => {}
                w if depth == 0 => words.push(w),
                _ => {}
            }
        }
        let base = words.join(" ");
        let ty = match base.as_str() {
            "void" => Ty::Void,
            "char" | "unsigned char" => Ty::Int(IntKind::U8),
            "signed char" => Ty::Int(IntKind::I8),
            "short" | "short int" | "signed short" | "signed short int" => Ty::Int(IntKind::I16),
            "unsigned short" | "unsigned short int" => Ty::Int(IntKind::U16),
            "int" | "signed" | "signed int" => Ty::Int(IntKind::I32),
            "unsigned" | "unsigned int" => Ty::Int(IntKind::U32),
            "long" | "long int" | "signed long" | "signed long int" | "long long" | "long long int" | "signed long long" | "signed long long int" => Ty::Int(IntKind::I64),
            "unsigned long" | "unsigned long int" | "unsigned long long" | "unsigned long long int" => Ty::Int(IntKind::U64),
            "float" => Ty::F32,
            "double" => Ty::F64,
            "_Bool" | "bool" => Ty::Bool,
            b if b.starts_with("enum ") => Ty::Int(IntKind::I32),
            b if b.starts_with("struct ") || b.starts_with("union ") => Ty::CNamed(self.names.get(b).cloned().unwrap_or_else(|| b.to_string())),
            b if self.typedefs.contains_key(b) => {
                let (under, record) = &self.typedefs[b];
                match record.as_ref().and_then(|r| self.names.get(r)) {
                    // A typedef of a struct stands for the struct, by the one name it goes by.
                    Some(n) => Ty::CNamed(n.clone()),
                    None if record.is_some() || under.starts_with("struct ") || under.starts_with("union ") => Ty::CNamed(b.to_string()),
                    None => self.c_type(under, level + 1)?,
                }
            }
            other => return Err(format!("uses the C type `{}`, which Uni cannot express", other)),
        };
        if ty == Ty::Void && depth == 0 {
            return Ok(Ty::Void);
        }
        let mut ty = ty;
        for _ in 0..depth {
            ty = Ty::Ptr(Box::new(ty));
        }
        Ok(ty)
    }
}

/// The names written as `alias.NAME` anywhere in the source: these are probed together, and a
/// name that turns out to be unused is ignored.
pub fn names_used(text: &str, alias: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = vec![];
    let pat = format!("{}.", alias);
    let mut i = 0;
    while let Some(at) = text[i..].find(&pat) {
        let start = i + at;
        i = start + pat.len();
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_' || bytes[start - 1] == b'.') {
            continue;
        }
        let name: String = text[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if !name.is_empty() && name.chars().next().map(|c| !c.is_ascii_digit()).unwrap_or(false) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}
