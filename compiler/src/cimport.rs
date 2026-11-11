//! `import c "header.h"`: reads the declarations a program uses from clang's own parse of
//! the headers (SPEC.md section 14), so signatures and constant types are exactly what the
//! C compiler sees.
//!
//! Every name the program writes after the C namespace is probed in one small C file:
//! `__auto_type uni_probe_v_NAME = (NAME);` gives the type of a function (as a pointer to
//! it) or of a constant macro, and `NAME *uni_probe_t_NAME;` tells that `NAME` is a type.
//! `clang -ast-dump` prints the type of each probe, desugared, which is then mapped to Uni.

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

/// What the headers say about each name: an item, or why it cannot be used.
pub type Probed = HashMap<String, Result<CItem, String>>;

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
    let mut out: Probed = HashMap::new();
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
                        out.insert(name.clone(), Err("not declared by the imported headers (function-like macros are not imported; declare the function with `extern fn`)".into()));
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

/// `'type'` or `'type':'desugared'` in a dump line: the desugared form when there is one.
fn quoted_type(rest: &str) -> Option<&str> {
    let quoted: Vec<&str> = rest.split('\'').collect();
    if quoted.len() >= 4 && quoted[2] == ":" {
        Some(quoted[3])
    } else if quoted.len() >= 2 {
        Some(quoted[1])
    } else {
        None
    }
}

/// Picks the probe declarations out of clang's AST dump, resolving typedef names with the
/// typedefs it lists.
fn parse_dump(dump: &str, out: &mut Probed) {
    let mut typedefs: HashMap<String, String> = HashMap::new();
    for line in dump.lines() {
        let Some(at) = line.find("TypedefDecl ") else { continue };
        let rest = &line[at..];
        let Some(q) = rest.find('\'') else { continue };
        let Some(name) = rest[..q].split_whitespace().last() else { continue };
        if let Some(t) = quoted_type(&rest[q..]) {
            typedefs.insert(name.to_string(), t.to_string());
        }
    }
    let types = Typedefs(typedefs);
    for line in dump.lines() {
        let Some(at) = line.find("uni_probe_") else { continue };
        if !line.trim_start().starts_with("VarDecl") && !line.contains("-VarDecl") {
            continue;
        }
        let rest = &line[at + "uni_probe_".len()..];
        let (kind, rest) = rest.split_at(1);
        let rest = &rest[1..];
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let Some(ty) = quoted_type(rest) else { continue };
        let item = if kind == "v" {
            if ty.contains("(*)") {
                parse_fn(ty, &types).map(|(params, ret, variadic)| CItem::Func { params, ret, variadic })
            } else {
                types.c_type(ty, 0).map(CItem::Value)
            }
        } else {
            // `T *uni_probe_t_T`: the type is a pointer to the named type.
            match types.c_type(ty, 0) {
                Ok(Ty::Ptr(inner)) => Ok(CItem::Type(*inner)),
                Ok(other) => Ok(CItem::Type(other)),
                Err(e) => Err(e),
            }
        };
        out.insert(name, item);
    }
}

/// `R (*)(A, B, ...)`
fn parse_fn(t: &str, types: &Typedefs) -> Result<(Vec<Ty>, Ty, bool), String> {
    let at = t.find("(*)").unwrap();
    let ret_text = t[..at].trim();
    if ret_text.contains('(') {
        return Err("returns a function pointer, which Uni cannot express".into());
    }
    let ret = types.c_type(ret_text, 0)?;
    let args = t[at + 3..].trim();
    let inner = args.strip_prefix('(').and_then(|a| a.strip_suffix(')')).ok_or_else(|| format!("has a type Uni cannot read: `{}`", t))?;
    let mut params = vec![];
    let mut variadic = false;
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
    for p in parts {
        let p = p.trim();
        if p == "..." {
            variadic = true;
        } else if p == "void" && params.is_empty() {
        } else {
            if p.contains('(') {
                return Err("takes a function pointer, which Uni cannot pass yet".into());
            }
            let ty = types.c_type(p, 0)?;
            if let Ty::CNamed(n) = &ty {
                return Err(format!("passes `{}` by value, which Uni cannot do yet", n));
            }
            params.push(ty);
        }
    }
    if let Ty::CNamed(n) = &ret {
        return Err(format!("returns `{}` by value, which Uni cannot receive yet", n));
    }
    Ok((params, ret, variadic))
}

struct Typedefs(HashMap<String, String>);

impl Typedefs {
/// Maps a C type to Uni, following the table in SPEC.md section 14.
fn c_type(&self, t: &str, level: u32) -> Result<Ty, String> {
    let t = t.trim();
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
        b if b.starts_with("struct ") || b.starts_with("union ") => Ty::CNamed(b.to_string()),
        b if level < 16 && self.0.contains_key(b) => {
            let under = self.0[b].clone();
            let base = under.replace("const ", "").replace("volatile ", "");
            let base = base.trim();
            if base.starts_with("struct ") || base.starts_with("union ") {
                // A typedef of a struct is spelled by its typedef name, which C accepts anywhere.
                Ty::CNamed(b.to_string())
            } else if under.contains('(') {
                return Err(format!("uses `{}`, a function pointer type, which Uni cannot pass yet", b));
            } else {
                self.c_type(&under, level + 1)?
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
