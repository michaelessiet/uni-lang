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

/// The compiler of a build for another machine (`toolchain::resolve`), when there is one:
/// its program and the arguments before every other, and the target triple.
static CROSS: std::sync::Mutex<Option<(String, Vec<String>, String)>> = std::sync::Mutex::new(None);

/// Headers are read for the machine a build is for: `cc` is the build's C compiler, chosen for
/// `--target`, with its arguments, or `None` for this machine.
pub fn set_target(cc: Option<&crate::toolchain::Cc>) {
    *CROSS.lock().unwrap() = cc.and_then(|c| Some((c.program.clone(), c.args.clone(), c.target.clone()?)));
}

/// The compiler used to read headers, with the arguments before every other. For this machine
/// it is `$UNI_CC` if that is clang, otherwise `clang`. For another it is the build's own
/// compiler when that is clang (the Android NDK's, or clang with `UNI_SYSROOT`) or `zig cc`,
/// which is clang, so that the headers are those of the target, with its types; otherwise, as
/// for a cross gcc, `clang --target=TRIPLE`, which finds the same GCC installation's headers.
fn clang() -> (String, Vec<String>) {
    if let Some((program, args, triple)) = CROSS.lock().unwrap().clone() {
        let name = Path::new(&program).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.contains("clang") || (name == "zig" && args.first().is_some_and(|a| a == "cc")) {
            return (program, args);
        }
        return ("clang".into(), vec![format!("--target={}", triple)]);
    }
    if let Ok(cc) = std::env::var("UNI_CC") {
        if cc.contains("clang") {
            return (cc, vec![]);
        }
    }
    ("clang".to_string(), vec![])
}

/// Clang, set to read C as the headers are read for a program: from `include_dir` and the
/// directories `$UNI_CFLAGS` names, for the machine the program is built for.
pub fn clang_command(include_dir: &Path) -> Command {
    let (program, args) = clang();
    let mut cmd = Command::new(program);
    cmd.args(args);
    // Blocks are on, as Apple's clang has them, so that a header declaring one (`int (^)(int)`)
    // still parses on other systems; only what uses one is out of reach.
    cmd.args(["-x", "c", "-std=gnu11", "-w", "-fblocks"]);
    cmd.arg(format!("-I{}", include_dir.display()));
    if let Ok(extra) = std::env::var("UNI_CFLAGS") {
        cmd.args(extra.split_whitespace().filter(|f| f.starts_with("-I") || f.starts_with("-D") || f.starts_with("-isystem")));
    }
    cmd
}

/// What headers were found to say, kept by `uni dev`, which checks the same program again
/// and again: reading the headers takes clang a good part of a second.
static MEMO: std::sync::Mutex<Option<HashMap<String, Probed>>> = std::sync::Mutex::new(None);

/// Keeps what `probe` finds for the rest of this process, while the headers it read from the
/// program's folder are unchanged.
pub fn remember_probes() {
    let mut m = MEMO.lock().unwrap();
    if m.is_none() {
        *m = Some(HashMap::new());
    }
}

pub fn probe(headers: &[String], names: &[String], include_dir: &Path) -> Result<Probed, String> {
    if MEMO.lock().unwrap().is_none() {
        return probe_now(headers, names, include_dir);
    }
    // The headers of the program's own folder are what may change while it is written.
    let mut stamps: Vec<String> = std::fs::read_dir(include_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|x| x == "h"))
                .map(|e| {
                    let m = e.metadata().ok();
                    format!("{}:{:?}/{:?}", e.file_name().to_string_lossy(), m.as_ref().and_then(|m| m.modified().ok()), m.map(|m| m.len()))
                })
                .collect()
        })
        .unwrap_or_default();
    stamps.sort();
    let key = format!("{}\u{0}{}\u{0}{}\u{0}{}\u{0}{}", headers.join(","), names.join(","), include_dir.display(), std::env::var("UNI_CFLAGS").unwrap_or_default(), stamps.join(","));
    if let Some(p) = MEMO.lock().unwrap().as_ref().and_then(|m| m.get(&key).cloned()) {
        return Ok(p);
    }
    let p = probe_now(headers, names, include_dir)?;
    if let Some(m) = MEMO.lock().unwrap().as_mut() {
        m.insert(key, p.clone());
    }
    Ok(p)
}

fn probe_now(headers: &[String], names: &[String], include_dir: &Path) -> Result<Probed, String> {
    let mut values: Vec<String> = names.to_vec();
    let mut types: Vec<String> = vec![];
    let mut out = Probed::default();
    let dir = std::env::temp_dir().join(format!("uni-probe-{}-{}", std::process::id(), names.len()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("probe.c");
    let result = (|| {
        // A name that is not a value is tried as a type, then as a struct's tag and a union's
        // (`struct timeval` has no typedef); one that is none of them is missing.
        let mut tags: Vec<(String, &str)> = vec![];
        for _round in 0..5 {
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
            for (t, kw) in &tags {
                // `struct t *p` declares `struct t` when no header did: a tag counts only
                // where the headers define it, which `sizeof` checks on the same line.
                src.push_str(&format!("{kw} {t} *uni_probe_t_{t}; (void)sizeof({kw} {t});\n"));
                lines.push((t.clone(), false));
            }
            src.push_str("}\n");
            std::fs::write(&file, &src).map_err(|e| format!("cannot write {}: {}", file.display(), e))?;
            let mut cmd = clang_command(include_dir);
            cmd.args(["-fsyntax-only", "-ferror-limit=0", "-Xclang", "-ast-dump"]);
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
            let mut next_tags = vec![];
            for (i, (name, is_value)) in lines.iter().enumerate() {
                let tag = tags.iter().find(|(t, _)| t == name).map(|(_, kw)| *kw);
                if failed.contains(&i) {
                    if *is_value {
                        next_types.push(name.clone());
                    } else if tag.is_none() {
                        next_types.retain(|t| t != name);
                        next_tags.push((name.clone(), "struct"));
                    } else if tag == Some("struct") {
                        next_tags.push((name.clone(), "union"));
                    } else {
                        out.items.insert(name.clone(), Err("not declared by the imported headers (function-like macros are not imported; declare the function with `extern fn`)".into()));
                    }
                } else if *is_value {
                    next_values.push(name.clone());
                } else if let Some(kw) = tag {
                    next_tags.push((name.clone(), kw));
                }
            }
            values = next_values;
            types = next_types;
            tags = next_tags;
        }
        Err("the C headers could not be read".to_string())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|_| out)
}

/// The column a dump line's node starts at: its depth in the tree.
pub(crate) fn node_col(line: &str) -> usize {
    line.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(0)
}

/// The name a declaration line gives before its first quoted type: `col:33 origin 'double'`.
pub(crate) fn decl_name(line: &str) -> Option<&str> {
    let q = line.find('\'')?;
    line[..q].split_whitespace().last()
}

/// The first quoted type of a dump line, as written (the sugared form): `'CGFloat':'double'`
/// gives `CGFloat`. Annotations that do not change the type are taken out (`plain_type`).
pub(crate) fn written_type(line: &str) -> Option<String> {
    let q = line.find('\'')?;
    line[q..].split('\'').nth(1).map(plain_type)
}

/// Nullability qualifiers, which say whether a pointer may be null but leave its type as it is.
const NULLABILITY: [&str; 7] = ["_Nonnull", "_Nullable", "_Null_unspecified", "_Nullable_result", "__nonnull", "__nullable", "__null_unspecified"];

/// The words of C's own types and qualifiers: in a type clang prints, any other word is a
/// typedef's name, a struct's, union's or enum's tag, or a macro that stands for an attribute.
const C_TYPE_WORDS: [&str; 39] = [
    "void", "char", "short", "int", "long", "signed", "unsigned", "float", "double", "_Bool", "bool", "_Complex", "_Imaginary", "__int128", "_Float16", "__fp16", "__bf16", "_Float32", "_Float64", "_Float128", "__float128", "__ibm128", "_BitInt", "_Atomic", "_Decimal32", "_Decimal64", "_Decimal128", "const", "volatile", "restrict", "__restrict", "__restrict__", "__unaligned", "struct", "union", "enum", "typeof", "__typeof__", "__attribute__",
];

/// Bounds annotations with arguments, which say how long the memory behind a pointer is.
const BOUNDS: [&str; 6] = ["__counted_by", "__counted_by_or_null", "__sized_by", "__sized_by_or_null", "__ended_by", "__terminated_by"];

/// Bounds annotations without arguments.
const BOUNDS_WORDS: [&str; 5] = ["__single", "__unsafe_indexable", "__indexable", "__bidi_indexable", "__null_terminated"];

/// How clang prints a function type that does not return.
const NORETURN: &str = "__attribute__((noreturn))";

/// Calling conventions: a function pointer with one is called differently, so it keeps the
/// attribute, which Uni then cannot express.
const CALLING_CONVENTIONS: [&str; 18] = [
    "ms_abi", "sysv_abi", "stdcall", "fastcall", "thiscall", "vectorcall", "regcall", "pascal", "pcs", "regparm", "preserve_most", "preserve_all", "swiftcall", "swiftasynccall", "intel_ocl_bicc", "aarch64_vector_pcs", "aarch64_sve_pcs", "preserve_none",
];

/// A type as clang prints it, without what does not change it: nullability qualifiers
/// (`int (* _Nonnull)(const void *)`, as Apple's headers write them) and attributes
/// (`__attribute__((noescape)) void (*)(void)`), except those of a function's type: a calling
/// convention and `noreturn`. What is left is C that any C compiler reads.
pub fn plain_type(t: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < t.len() {
        let c = t[i..].chars().next().unwrap_or(' ');
        if !(c.is_ascii_alphabetic() || c == '_') {
            out.push(c);
            i += c.len_utf8();
            continue;
        }
        let word: String = t[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let after = i + word.len();
        // A word with arguments: from it to the parenthesis that closes the first.
        let open = after + (t[after..].len() - t[after..].trim_start().len());
        let args_end = if t[open..].starts_with('(') { matching(t, open).map(|e| e + 1) } else { None };
        match (word.as_str(), args_end) {
            ("__attribute__", Some(end)) => {
                let name: String = t[open..end].trim_start_matches(|c: char| c == '(' || c.is_whitespace()).chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                // `noreturn` is part of a function's type too: C passes a function where one
                // that does not return is expected only by a cast.
                let name = name.trim_matches('_');
                if CALLING_CONVENTIONS.contains(&name) || name == "noreturn" {
                    out.push_str(&t[i..end]);
                }
                out.push(' ');
                i = end;
            }
            // Bounds annotations, as Apple's newer headers write them: `char * __counted_by(n)`.
            (w, Some(end)) if BOUNDS.contains(&w) => {
                out.push(' ');
                i = end;
            }
            (w, _) if NULLABILITY.contains(&w) || BOUNDS_WORDS.contains(&w) => {
                out.push(' ');
                i = after;
            }
            _ => {
                out.push_str(&word);
                i = after;
            }
        }
    }
    // One space between words, none inside parentheses: `int (* )(void *)` is `int (*)(void *)`.
    let mut clean = String::new();
    for w in out.split_whitespace() {
        if !clean.is_empty() && !clean.ends_with('(') && !w.starts_with([')', ',']) {
            clean.push(' ');
        }
        clean.push_str(w);
    }
    clean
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
                let ty = written_type(fnode).unwrap_or_default();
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
        let written = written.as_str();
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
        let ty = ty.as_str();
        if kind == "v" {
            if let Some(Ok((_, args))) = fn_ptr_parts(ty) {
                // A function pointer that does not return takes a Uni function by a cast.
                out.fn_params.insert(name.clone(), args.iter().map(|a| d.fn_ptr_spelling(a, 0).filter(|s| !s.contains("__attribute__"))).collect());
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
    // The declarator is the first parenthesis: `R (*)(A)`, or a block, `R (^)(A)`.
    let at = t.find('(')?;
    match t[at + 1..].trim_start().chars().next() {
        Some('*') => {}
        Some('^') => return Some(Err(format!("uses `{}`, a block, which Uni cannot express", t))),
        // Clang writes a function with a calling convention as `R ((*))(A) __attribute__((ms_abi))`.
        Some('(') if t.contains("__attribute__") => return Some(Err(format!("uses `{}`, a function with another calling convention, which Uni cannot express", t))),
        _ => return None,
    }
    let Some(close) = matching(t, at) else { return Some(Err(format!("has a type Uni cannot read: `{}`", t))) };
    if t[at + 1..close].trim() != "*" {
        return Some(Err(format!("uses `{}`, which Uni cannot express", t)));
    }
    let open = close + 1 + (t[close + 1..].len() - t[close + 1..].trim_start().len());
    let (inner, tail) = match matching(t, open) {
        Some(end) if t[open..].starts_with('(') => (&t[open + 1..end], t[end + 1..].trim()),
        _ => return Some(Err(format!("has a type Uni cannot read: `{}`", t))),
    };
    // The function's own attributes follow its parameters: one that does not return is
    // called as any other; one with another calling convention is not.
    let tail = tail.replace(NORETURN, "");
    if tail.contains("__attribute__") {
        return Some(Err(format!("uses `{}`, a function with another calling convention, which Uni cannot express", t)));
    }
    if !tail.trim().is_empty() {
        return Some(Err(format!("has a type Uni cannot read: `{}`", t)));
    }
    let mut params: Vec<String> = split_args(inner).iter().map(|p| p.trim().to_string()).collect();
    if params.len() == 1 && params[0] == "void" {
        params.clear();
    }
    Some(Ok((t[..at].trim().to_string(), params)))
}

/// The index of the parenthesis that closes the one at `open`.
pub(crate) fn matching(t: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, ch) in t.get(open..)?.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// A C argument list without its parentheses, split at the commas outside parentheses.
pub(crate) fn split_args(inner: &str) -> Vec<String> {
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

    /// A type without the macros that stand for attributes in it. Clang prints an attribute
    /// a header writes through a macro as the macro's name (`__sort_noescape int (*)(...)`),
    /// and every other word of a type it prints is a keyword, a typedef's name or a tag.
    fn without_macros(&self, t: &str) -> String {
        // An unnamed struct is printed with where it is (`struct (unnamed at x.h:3:5)`). An
        // attribute's arguments are parts of their own, and kept.
        if t.contains("(unnamed") || t.contains("(anonymous") {
            return t.to_string();
        }
        // Each part between parentheses and commas is one type: a word there that is not
        // known is a macro if the part has a type besides it, and otherwise the type itself.
        let mut out = String::new();
        let mut dropped = false;
        for part in t.split_inclusive(['(', ')', ',']) {
            let words: Vec<&str> = part.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
            let mut known = vec![];
            let mut tag = false;
            for w in &words {
                known.push(tag || w.starts_with(|c: char| c.is_ascii_digit()) || C_TYPE_WORDS.contains(w) || self.typedefs.contains_key(*w));
                tag = matches!(*w, "struct" | "union" | "enum");
            }
            let has_type = words.iter().zip(&known).any(|(w, k)| *k && !matches!(*w, "const" | "volatile" | "restrict" | "__restrict" | "__restrict__" | "__unaligned"));
            if !has_type || known.iter().all(|k| *k) {
                out.push_str(part);
                continue;
            }
            dropped = true;
            let mut word = String::new();
            let mut i = 0;
            for ch in part.chars().chain(['\0']) {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    word.push(ch);
                    continue;
                }
                if !word.is_empty() {
                    if known[i] {
                        out.push_str(&word);
                    }
                    i += 1;
                    word.clear();
                }
                if ch != '\0' {
                    out.push(ch);
                }
            }
        }
        if dropped {
            plain_type(&out)
        } else {
            t.to_string()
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
        let t = self.without_macros(t);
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
        let t = self.without_macros(t);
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
                "const" | "volatile" | "restrict" | "__restrict" | "__restrict__" | "__unaligned" => {}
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
                    // `typedef struct x *X` is a pointer to the struct, not the struct.
                    None if record.is_some() || ((under.starts_with("struct ") || under.starts_with("union ")) && !under.contains(['*', '[', '('])) => Ty::CNamed(b.to_string()),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A dump line of a probe, as clang writes it.
    fn probe_line(name: &str, ty: &str) -> String {
        format!("    | `-VarDecl 0x1 <col:1, col:29> col:13 uni_probe_v_{} '{}' cinit\n", name, ty)
    }

    #[test]
    fn annotations_are_taken_out() {
        assert_eq!(plain_type("int (* _Nonnull)(const void *, const void *)"), "int (*)(const void *, const void *)");
        assert_eq!(plain_type("char * _Nullable * _Nonnull"), "char * *");
        assert_eq!(plain_type("void * _Null_unspecified"), "void *");
        assert_eq!(plain_type("int * _Nullable_result"), "int *");
        assert_eq!(plain_type("void (*)(__attribute__((noescape)) void (*)(void))"), "void (*)(void (*)(void))");
        // As do a calling convention and `noreturn`, which change a function's type.
        assert_eq!(plain_type("void (* _Nonnull)(int) __attribute__((noreturn))"), "void (*)(int) __attribute__((noreturn))");
        assert_eq!(plain_type("int __attribute__((aligned(8)))"), "int");
        assert_eq!(plain_type("char * __counted_by(n) _Nullable"), "char *");
        assert_eq!(plain_type("const char * __single __terminated_by(0)"), "const char *");
        // A name that only starts like a qualifier is a name.
        assert_eq!(plain_type("_Nonnull_t *"), "_Nonnull_t *");
        assert_eq!(plain_type("void ((*))(int) __attribute__((ms_abi))"), "void ((*))(int) __attribute__((ms_abi))");
    }

    #[test]
    fn function_pointers_blocks_and_conventions() {
        let parts = fn_ptr_parts("void (*)(void *, size_t, size_t, int (*)(const void *, const void *))").unwrap().unwrap();
        assert_eq!(parts, ("void".to_string(), vec!["void *".to_string(), "size_t".into(), "size_t".into(), "int (*)(const void *, const void *)".into()]));
        assert_eq!(fn_ptr_parts("int"), None);
        assert_eq!(fn_ptr_parts("_Atomic(int)"), None);
        assert!(fn_ptr_parts("void (^)(int)").unwrap().unwrap_err().contains("a block"));
        // A block's parameters may hold a function pointer: it is still a block.
        assert!(fn_ptr_parts("int (^)(int (*)(void))").unwrap().unwrap_err().contains("a block"));
        assert!(fn_ptr_parts("void ((*))(int) __attribute__((ms_abi))").unwrap().unwrap_err().contains("calling convention"));
        assert!(fn_ptr_parts("void (*)(int) __attribute__((ms_abi))").unwrap().unwrap_err().contains("calling convention"));
        assert_eq!(fn_ptr_parts("void (*)(int) __attribute__((noreturn))"), Some(Ok(("void".to_string(), vec!["int".to_string()]))));
        assert!(fn_ptr_parts("int (*)(int) junk").unwrap().is_err());
    }

    /// What clang prints for Apple's `qsort`, `qsort_b` and `atexit_b`, and for attributes
    /// written through macros: each reads as what it is, and a block spoils only its own.
    #[test]
    fn apple_declarations() {
        let mut dump = String::new();
        dump.push_str("|-TypedefDecl 0x2 <line:1:1, col:23> col:23 referenced size_t 'unsigned long'\n");
        dump.push_str("| `-BuiltinType 0x3 'unsigned long'\n");
        dump.push_str("|-TypedefDecl 0x4 <line:2:1, col:26> col:26 referenced cmp_t 'int (* _Nullable)(const void * _Nonnull, const void * _Nonnull)':'int (*)(const void * _Nonnull, const void * _Nonnull)'\n");
        dump.push_str(&probe_line("qsort", "void (*)(void * _Nonnull, size_t, size_t, int (* _Nonnull)(const void *, const void *))"));
        dump.push_str(&probe_line("qsort_b", "void (*)(void * _Nonnull, size_t, size_t, __attribute__((noescape)) int (^ _Nonnull)(const void *, const void *))"));
        dump.push_str(&probe_line("sort_with", "int (*)(void *, cmp_t)"));
        dump.push_str(&probe_line("sort_noescape", "void (*)(void *, __sort_noescape int (*)(const void *, const void *))"));
        dump.push_str(&probe_line("first", "char * _Nullable (*)(char * _Nullable * _Nonnull)"));
        dump.push_str(&probe_line("on_fail", "void (*)(void (* _Nonnull)(int) __attribute__((noreturn)))"));
        dump.push_str(&probe_line("exit", "void (*)(int) __attribute__((noreturn))"));
        dump.push_str(&probe_line("win", "void (*)(MSABI void ((* _Nonnull))(int) __attribute__((ms_abi)))"));
        let mut out = Probed::default();
        parse_dump(&dump, &mut out);
        let func = |name: &str| match &out.items[name] {
            Ok(CItem::Func { params, ret, .. }) => (params.clone(), ret.clone()),
            other => panic!("{}: {:?}", name, other),
        };
        let compare = Ty::CFn(vec![Ty::Ptr(Box::new(Ty::Void)), Ty::Ptr(Box::new(Ty::Void))], Box::new(Ty::Int(IntKind::I32)));
        let u64t = Ty::Int(IntKind::U64);
        let vp = Ty::Ptr(Box::new(Ty::Void));
        assert_eq!(func("qsort"), (vec![vp.clone(), u64t.clone(), u64t.clone(), compare.clone()], Ty::Void));
        assert_eq!(out.fn_params["qsort"][3].as_deref(), Some("int (*)(const void *, const void *)"));
        assert_eq!(func("sort_with"), (vec![vp.clone(), compare.clone()], Ty::Int(IntKind::I32)));
        assert_eq!(out.fn_params["sort_with"][1].as_deref(), Some("int (*)(const void *, const void *)"));
        assert_eq!(func("sort_noescape"), (vec![vp.clone(), compare.clone()], Ty::Void));
        assert_eq!(out.fn_params["sort_noescape"][1].as_deref(), Some("int (*)(const void *, const void *)"));
        let byte_ptr = Ty::Ptr(Box::new(Ty::Int(IntKind::U8)));
        assert_eq!(func("first"), (vec![Ty::Ptr(Box::new(byte_ptr.clone()))], byte_ptr));
        // A function that does not return is called as any other; a Uni function given for one
        // that does not return is passed with a cast, not through a function of its spelling.
        assert_eq!(func("exit"), (vec![Ty::Int(IntKind::I32)], Ty::Void));
        assert_eq!(func("on_fail").0, vec![Ty::CFn(vec![Ty::Int(IntKind::I32)], Box::new(Ty::Void))]);
        assert_eq!(out.fn_params["on_fail"], vec![None]);
        assert!(out.items["qsort_b"].as_ref().unwrap_err().contains("a block"));
        assert!(out.items["win"].as_ref().unwrap_err().contains("calling convention"));
    }
}
