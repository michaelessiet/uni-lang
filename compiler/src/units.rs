//! A debug build's C as several files (translation units), so that editing one Uni file
//! compiles only the C that changed.
//!
//! Each file of the program becomes a unit (several, for a large one); the standard
//! library's functions are shared out among units of their own, and so are the helpers
//! every file uses (drop, copy, print, hash, method tables) with the C `main`. A function
//! belongs to the file it is written in: a closure to the file of the function around it, and
//! each copy of a generic function to the file that defines the generic. Where functions are
//! shared out among several units, each goes to the one its C name hashes to; within a unit
//! they are in the order of their C names. Neither moves when other files change.
//!
//! A unit holds only the declarations it uses. Its text is scanned for identifiers; the
//! prototypes it names come first, then the types those and the text name, followed through
//! the types they name in turn, each in the order the whole program has them, which C
//! accepts. So a unit's text changes only when its own functions change or something they
//! use does, and an unchanged unit is the same text as before, whose object file the build
//! cache has (`objects.rs`).
//!
//! Every unit includes the same runtime header (`split_runtime`), precompiled where the C
//! compiler can. It declares the runtime's functions, which are defined once, in the
//! runtime's own object file. Functions that other units call lose their `static`: a unit's
//! top-level `static` declarations become external ones. The runtime's mutable state is
//! declared with `UNI_GLOBAL` (see the top of `runtime.h`), so that it too is defined once,
//! in the runtime's object file.

pub mod reach;

use std::collections::{HashMap, HashSet};

use crate::codegen::{self, Parts};
use crate::ir::Program;
use crate::source::Source;

/// One C file of a split build.
pub struct Unit {
    /// What it holds, for people: a Uni file's path, `<std>` or `<helpers>`, and which of
    /// several it is (`<std> (2/8)`).
    pub name: String,
    pub text: String,
}

/// The runtime of a split build, as two C texts.
pub struct Runtime {
    /// What every unit starts with: the runtime's types and macros, and declarations of its
    /// functions and of its state.
    pub header: String,
    /// The runtime's own C file: its functions and its state, defined once for the program.
    pub object: String,
}

/// The whole runtime, every part of it, for a split build. Its functions are defined once,
/// in the runtime's object file, and only declared in the header the units include. If the
/// runtime's text cannot be taken apart (see `externalize_runtime`), its functions stay
/// `static`, compiled into each unit that calls them, which is slower but the same program.
pub fn split_runtime() -> Runtime {
    let mut all = String::new();
    for part in [codegen::RUNTIME, codegen::RUNTIME_ASYNC, codegen::RUNTIME_SYNC, codegen::RUNTIME_MAP, codegen::RUNTIME_STD] {
        all.push_str(part);
    }
    let (decls, defs) = externalize_runtime(&all).unwrap_or_else(|| (all.clone(), all.clone()));
    // `runtime_math.h` has tables, which only the object file needs.
    const MATH: &str = "double uni_m_sin(double x);\ndouble uni_m_cos(double x);\ndouble uni_m_tan(double x);\n\
        double uni_m_atan2(double y, double x);\ndouble uni_m_exp(double x);\ndouble uni_m_log(double x);\n\
        double uni_m_pow(double x, double y);\n";
    // `@skip_waits` is in it for every program, so that `uni run` and `uni test` share objects.
    const DEFINES: &str = "#define UNI_SPLIT 1\n#define UNI_SKIP_WAITS 1\n";
    let mut header = format!("/* The Uni runtime, shared by every C file of a program built in parts. */\n{}", DEFINES);
    header.push_str(&decls);
    header.push_str(MATH);
    header.push_str(codegen::UNI_SYM_MACROS);
    // The program's own reads of the clock are noted, for `uni test`; those of the runtime, whose
    // event loop looks at it all the time, aren't.
    header.push_str("#define uni_now_ms() uni_time_now_ms()\n");
    let mut object = format!("/* The Uni runtime's functions and state, for a program built in parts. */\n{}#define UNI_RUNTIME_TU 1\n{}", DEFINES, defs);
    object.push_str("#define UNI_MATH\n");
    object.push_str(codegen::RUNTIME_MATH);
    Runtime { header, object }
}

/// Where the top-level declaration starting at `start` ends: after the `;` or the closing
/// `}` outside any braces, and the rest of that line. Strings, characters and comments are
/// skipped. `None` if it does not end.
fn decl_end(text: &str, start: usize) -> Option<usize> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (start, 0i32);
    let line_end = |j: usize| text[j..].find('\n').map(|n| j + n + 1).unwrap_or(text.len());
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                let q = b[i];
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i = line_end(i) - 1;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(line_end(i + 1));
                }
                if depth < 0 {
                    return None;
                }
            }
            b';' if depth == 0 => return Some(line_end(i + 1)),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The runtime as declarations for the units and definitions for its object file: each
/// top-level `static` function (a line starting with `static` or `UNI_UNUSED static`) loses
/// `static` and `inline`, and in the declarations its body becomes `;`. Everything else is
/// the same in both. Runtime functions are written with their bodies indented, so a line
/// that starts with `static` is a top-level declaration. `None` if a declaration does not end.
fn externalize_runtime(text: &str) -> Option<(String, String)> {
    let (mut decls, mut defs) = (String::with_capacity(text.len() / 2), String::with_capacity(text.len()));
    let mut i = 0;
    while i < text.len() {
        let line_end = text[i..].find('\n').map(|n| i + n + 1).unwrap_or(text.len());
        let line = &text[i..line_end];
        if line.starts_with("static ") || line.starts_with("UNI_UNUSED static ") {
            let end = decl_end(text, i)?;
            let decl = &text[i..end];
            let head_end = decl.find(['{', ';', '='])?;
            let head = &decl[..head_end];
            let is_fn = head.contains('(') && decl.as_bytes()[head_end] != b'=';
            if is_fn {
                let paren = head.find('(').unwrap();
                let mut prefix = head[..paren].replacen("static ", "", 1);
                if let Some(at) = prefix.find("inline ").filter(|&at| at == 0 || prefix.as_bytes()[at - 1] == b' ') {
                    prefix.replace_range(at..at + "inline ".len(), "");
                }
                let head = format!("{}{}", prefix, &head[paren..]);
                if decl.as_bytes()[head_end] == b'{' {
                    decls.push_str(head.trim_end());
                    decls.push_str(";\n");
                } else {
                    decls.push_str(&head);
                    decls.push_str(&decl[head_end..]);
                }
                defs.push_str(&head);
                defs.push_str(&decl[head_end..]);
                i = end;
                continue;
            }
        }
        decls.push_str(line);
        defs.push_str(line);
        i = line_end;
    }
    Some((decls, defs))
}

/// The identifiers in a piece of C. Words inside string literals count too, which only ever
/// adds a declaration that is not needed.
fn idents(text: &str) -> HashSet<&str> {
    let b = text.as_bytes();
    let mut out = HashSet::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.insert(&text[start..i]);
        } else if c.is_ascii_digit() {
            // A number's suffix or hex digits are not names.
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') && !s.as_bytes()[0].is_ascii_digit()
}

/// A type declaration: its text and the names it declares.
struct Item<'a> {
    text: &'a str,
    declares: Vec<&'a str>,
    /// The names it uses.
    uses: Vec<&'a str>,
    /// Not understood: kept in every unit.
    always: bool,
}

/// Top-level declarations, each ending with the `;` outside any braces.
fn type_items(text: &str) -> Vec<Item<'_>> {
    let mut out = vec![];
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ';' if depth == 0 => {
                let end = i + 1;
                // The newline after it belongs to it.
                let end = if text[end..].starts_with('\n') { end + 1 } else { end };
                let item = &text[start..end];
                out.push(declared(item));
                start = end;
            }
            _ => {}
        }
    }
    if !text[start..].trim().is_empty() {
        out.push(Item { text: &text[start..], uses: idents(&text[start..]).into_iter().collect(), declares: vec![], always: true });
    }
    out
}

/// What a type declaration declares: `typedef ... Name;`, `struct Name { ... };`, and the
/// constants of an `enum { ... }`.
fn declared(item: &str) -> Item<'_> {
    let t = item.trim_start();
    let mut declares = vec![];
    fn enum_constants(s: &str) -> Vec<&str> {
        let (Some(open), Some(close)) = (s.find('{'), s.rfind('}')) else { return vec![] };
        s[open + 1..close].split(',').filter_map(|part| part.split('=').next().map(|n| n.trim())).filter(|n| is_ident(n)).collect()
    }
    if t.starts_with("typedef ") {
        let body = t.trim_end().trim_end_matches(';');
        let last = body.rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
        if !is_ident(last) {
            return Item { text: item, uses: idents(item).into_iter().collect(), declares, always: true };
        }
        declares.push(last);
        if t.starts_with("typedef enum") {
            declares.extend(enum_constants(t));
        }
        return Item { text: item, uses: idents(item).into_iter().collect(), declares, always: false };
    }
    if let Some(rest) = t.strip_prefix("struct ").or_else(|| t.strip_prefix("union ")) {
        let name = rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
        if is_ident(name) {
            declares.push(name);
            return Item { text: item, uses: idents(item).into_iter().collect(), declares, always: false };
        }
    }
    if t.starts_with("enum ") || t.starts_with("enum{") {
        declares.extend(enum_constants(t));
        return Item { text: item, uses: idents(item).into_iter().collect(), declares, always: false };
    }
    Item { text: item, uses: idents(item).into_iter().collect(), declares, always: true }
}

/// The type declarations of a piece of C, each with the names it declares.
fn declared_items(text: &str) -> Vec<(Vec<&str>, &str)> {
    type_items(text).into_iter().map(|i| (if i.always { vec![] } else { i.declares }, i.text)).collect()
}

/// The name a declaration line declares: the identifier before its parameter list, or the
/// last one of an object's declaration.
fn proto_name(line: &str) -> Option<&str> {
    let mut s = line;
    // Attributes come before the name and have parentheses of their own.
    let head_end = loop {
        let open = s.find('(')?;
        let before = s[..open].trim_end();
        if before.ends_with("__attribute__") {
            // Skip to the end of `__attribute__((...))`.
            let mut depth = 0;
            let mut end = None;
            for (i, c) in s[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(open + i + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            s = &s[end?..];
            continue;
        }
        break before;
    };
    let name = head_end.rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?;
    if is_ident(name) {
        Some(name)
    } else {
        None
    }
}

/// The name an object declaration (no parameter list) declares.
fn object_name(line: &str) -> Option<&str> {
    let body = line.trim_end().strip_suffix(';')?;
    let body = body.split('=').next()?.trim_end();
    let body = body.split('[').next()?.trim_end();
    let name = body.rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?;
    if is_ident(name) {
        Some(name)
    } else {
        None
    }
}

/// A top-level declaration with the linkage a split build needs: whatever one unit defines
/// another may use, so nothing is `static`; and an object declared ahead of its definition
/// is `extern`.
fn external(line: &str) -> String {
    let Some(rest) = line.strip_prefix("static ") else { return line.to_string() };
    let rest = rest.strip_prefix("inline ").unwrap_or(rest);
    let rest = rest.replacen("__attribute__((noinline)) inline ", "__attribute__((noinline)) ", 1);
    if rest.starts_with("const ") && !rest.contains('(') && !rest.contains('=') && rest.trim_end().ends_with(';') {
        return format!("extern {}", rest);
    }
    rest
}

/// `external` for every top-level line of a piece of C. Lines inside a function are indented,
/// so a line that starts with `static` is a top-level declaration.
fn external_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.starts_with("static ") {
            out.push_str(&external(line));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// How much C one unit holds, at most, before its functions are shared out among several:
/// small enough that a large file's units compile in parallel and an edit recompiles part of
/// it, large enough that each unit's fixed cost (starting the C compiler, about 20 ms) stays
/// small beside its code. A file of the program is a unit of its own, however small, since it
/// is what people edit; the standard library's files and the helpers are shared out together.
const FILE_CHUNK: usize = 48 * 1024;
const POOL_CHUNK: usize = 64 * 1024;

/// Named pieces of C shared out among units of at most about `chunk` bytes. A piece goes to
/// the unit its name hashes to, so a piece that changes leaves the other units as they were.
/// The number of units is a power of two, so it changes only when the C doubles or halves.
fn chunks(label: &str, items: &[(&str, &str)], chunk: usize) -> Vec<(String, String)> {
    let total: usize = items.iter().map(|i| i.1.len()).sum();
    let k = total.div_ceil(chunk).max(1).next_power_of_two();
    let mut out = vec![String::new(); k];
    for (name, text) in items {
        out[(codegen::fnv(name) % k as u64) as usize].push_str(text);
    }
    out.into_iter().enumerate().filter(|(_, t)| !t.trim().is_empty()).map(|(i, t)| (if k == 1 { label.to_string() } else { format!("{} ({}/{})", label, i + 1, k) }, t)).collect()
}

/// The top-level definitions of a piece of C: each ends at the `}` or `;` that closes it.
fn top_level(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let (mut i, mut depth, mut start) = (0usize, 0i32, 0usize);
    let mut out: Vec<(usize, usize)> = vec![];
    // The end of the line from `j`, with its newline.
    let line_end = |j: usize| text[j..].find('\n').map(|n| j + n + 1).unwrap_or(text.len());
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                let q = b[i];
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 1;
            }
            b'{' => depth += 1,
            b'}' | b';' if depth == 0 || (b[i] == b'}' && depth == 1) => {
                if b[i] == b'}' {
                    depth -= 1;
                }
                let end = line_end(i + 1);
                out.push((start, end));
                start = end;
                i = end;
                continue;
            }
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    if start < text.len() {
        // Blank lines at the end belong to the last definition.
        match out.last_mut() {
            Some(last) if text[start..].trim().is_empty() => last.1 = text.len(),
            _ => out.push((start, text.len())),
        }
    }
    out.into_iter().map(|(a, z)| &text[a..z]).collect()
}

/// The name a definition defines: the identifier before its parameters, or an object's.
fn defined_name(item: &str) -> &str {
    let head_end = item.find(['{', ';', '=']).unwrap_or(item.len());
    let head = &item[..head_end];
    if head.contains('(') {
        if let Some(n) = proto_name(head) {
            return n;
        }
    }
    head.trim_end().rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("")
}

/// The helpers' definitions in groups that may go to different units: a definition with no
/// declaration of its own (a method table's entries) stays with the ones that use it.
fn helper_groups(text: &str, declared: &HashSet<&str>) -> Vec<(String, String)> {
    let items = top_level(text);
    let names: Vec<&str> = items.iter().map(|i| defined_name(i)).collect();
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, n) in names.iter().enumerate() {
        if !declared.contains(n) {
            by_name.insert(n, i);
        }
    }
    let mut parent: Vec<usize> = (0..items.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, item) in items.iter().enumerate() {
        for n in idents(item) {
            if let Some(&j) = by_name.get(n) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut groups: Vec<(String, String)> = vec![];
    let mut group_of: HashMap<usize, usize> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let r = root(&mut parent, i);
        let g = *group_of.entry(r).or_insert_with(|| {
            groups.push((names[r].to_string(), String::new()));
            groups.len() - 1
        });
        groups[g].1.push_str(item);
    }
    groups
}

/// The program's C as units: one per Uni file with functions, the helpers, and `main`.
pub fn split(parts: &Parts, p: &Program, src: &Source) -> Vec<Unit> {
    // Declarations, each with what it declares.
    let mut types: Vec<Item> = type_items(&parts.fwd);
    types.extend(type_items(&parts.defs));
    let mut type_by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, it) in types.iter().enumerate() {
        for &n in &it.declares {
            type_by_name.entry(n).or_default().push(i);
        }
    }
    let protos: Vec<&str> = parts.protos.split_inclusive('\n').filter(|l| !l.trim().is_empty()).collect();
    let mut proto_by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut proto_always = vec![];
    for (i, l) in protos.iter().enumerate() {
        let name = if l.contains('(') { proto_name(l) } else { object_name(l) };
        match name {
            Some(n) if !l.starts_with('#') => proto_by_name.entry(n).or_default().push(i),
            _ => proto_always.push(i),
        }
    }
    let protos_ext: Vec<String> = protos.iter().map(|l| external(l)).collect();
    let proto_idents: Vec<Vec<&str>> = protos.iter().map(|l| idents(l).into_iter().collect()).collect();
    // The types every unit has, and what they name. Each unit then looks only at the
    // declarations it uses: going through all of them for each unit made splitting
    // quadratic in the number of files.
    let always_types: Vec<usize> = (0..types.len()).filter(|&i| types[i].always).collect();
    let always_uses: Vec<&str> = always_types.iter().flat_map(|&i| types[i].uses.iter().copied()).collect();

    // Each unit's own code.
    let mut bodies: Vec<(String, String)> = vec![];
    let mut by_file: Vec<Vec<usize>> = vec![vec![]; src.files.len()];
    for (k, (fid, _)) in parts.fns.iter().enumerate() {
        by_file[src.file_index(p.fns[*fid].span.lo)].push(k);
    }
    let name_of = |k: usize| (p.fns[parts.fns[k].0].c_name.as_str(), parts.fns[k].1.as_str());
    let mut library: Vec<(&str, &str)> = vec![];
    for (file, fns) in by_file.into_iter().enumerate() {
        if fns.is_empty() {
            continue;
        }
        let mut items: Vec<(&str, &str)> = fns.into_iter().map(name_of).collect();
        if src.files[file].path.starts_with("<std>/") {
            library.extend(items);
            continue;
        }
        items.sort_by(|a, b| a.0.cmp(b.0));
        bodies.extend(chunks(&src.files[file].path, &items, FILE_CHUNK));
    }
    library.sort_by(|a, b| a.0.cmp(b.0));
    bodies.extend(chunks("<std>", &library, POOL_CHUNK));
    // The helpers and `main`: written for the whole program, so shared out as one pool.
    let helpers = format!("{}{}", parts.helpers, parts.tail);
    let declared: HashSet<&str> = proto_by_name.keys().copied().collect();
    let groups = helper_groups(&helpers, &declared);
    let mut groups: Vec<(&str, &str)> = groups.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    groups.push(("main", parts.main.as_str()));
    bodies.extend(chunks("<helpers>", &groups, POOL_CHUNK));

    let mut units = vec![];
    for (name, body) in bodies {
        if body.trim().is_empty() {
            continue;
        }
        let body = external_text(&body);
        let mut need: HashSet<&str> = idents(&body);
        // Prototypes the code names.
        let mut use_proto: HashSet<usize> = proto_always.iter().copied().collect();
        for n in need.clone() {
            if let Some(is) = proto_by_name.get(n) {
                use_proto.extend(is.iter().copied());
            }
        }
        for &i in &use_proto {
            need.extend(proto_idents[i].iter().copied());
        }
        // Types those name, and the types those name in turn.
        let mut use_type: HashSet<usize> = always_types.iter().copied().collect();
        need.extend(always_uses.iter().copied());
        let mut stack: Vec<&str> = need.iter().copied().collect();
        let mut seen: HashSet<&str> = need;
        while let Some(n) = stack.pop() {
            let Some(is) = type_by_name.get(n) else { continue };
            for &i in is {
                if use_type.insert(i) {
                    for &m in &types[i].uses {
                        if seen.insert(m) {
                            stack.push(m);
                        }
                    }
                }
            }
        }
        // In the order the whole program has them.
        let mut use_type: Vec<usize> = use_type.into_iter().collect();
        use_type.sort_unstable();
        let mut use_proto: Vec<usize> = use_proto.into_iter().collect();
        use_proto.sort_unstable();
        let mut text = String::with_capacity(body.len() + 4096);
        text.push_str(&parts.prelude);
        text.push_str("/* ---------- types ---------- */\n");
        for i in use_type {
            text.push_str(types[i].text);
        }
        text.push_str("/* ---------- declarations ---------- */\n");
        for i in use_proto {
            text.push_str(&protos_ext[i]);
        }
        text.push_str("/* ---------- code ---------- */\n");
        text.push_str(&body);
        units.push(Unit { name, text });
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_declarations() {
        assert_eq!(proto_name("static void uni_drop_x(uni_x *x);\n"), Some("uni_drop_x"));
        assert_eq!(proto_name("static __attribute__((noinline)) void uni_free_x(uni_x p);\n"), Some("uni_free_x"));
        assert_eq!(proto_name("static uni_task *fn_main(void);\n"), Some("fn_main"));
        assert_eq!(proto_name("extern int64_t uni_ext_abs(int64_t) __asm__(UNI_SYM(\"abs\"));\n"), Some("uni_ext_abs"));
        assert_eq!(object_name("static const uni_vt_Shape uni_vt_Shape_Circle;\n"), Some("uni_vt_Shape_Circle"));
        let items = type_items("typedef struct A A;\ntypedef enum E { E_X, E_Y } E;\nstruct A {\n    B b;\n};\nenum { T_P, T_Q };\nstruct C { int x; };\n");
        let names: Vec<Vec<&str>> = items.iter().map(|i| i.declares.clone()).collect();
        assert_eq!(names, vec![vec!["A"], vec!["E", "E_X", "E_Y"], vec!["A"], vec!["T_P", "T_Q"], vec!["C"]]);
    }

    #[test]
    fn linkage() {
        assert_eq!(external("static inline void f(int x) {\n"), "void f(int x) {\n");
        assert_eq!(external("static __attribute__((noinline)) inline int g(void);\n"), "__attribute__((noinline)) int g(void);\n");
        assert_eq!(external("static const uni_vt_I v;\n"), "extern const uni_vt_I v;\n");
        assert_eq!(external("static const uni_vt_I v = { a, b };\n"), "const uni_vt_I v = { a, b };\n");
        assert_eq!(external_text("static int f(void) {\n    static int n;\n    return n;\n}\n"), "int f(void) {\n    static int n;\n    return n;\n}\n");
    }
}
