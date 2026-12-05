//! Everything the imported C headers declare, for editors: completion after `c.` lists it, and
//! go to definition opens the header where it is declared. The functions, variables, typedefs
//! and enum constants come from clang's dump of the headers, the macros from its list of them
//! (`-E -dD`), which says where each is defined. A set of headers is read once, and again only
//! when one of the program's own headers changes.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::cimport::{decl_name, matching, node_col, split_args, written_type};
use crate::index::Kind;

#[derive(Clone, Debug)]
pub struct CDecl {
    pub kind: Kind,
    /// As C declares it: `unsigned long strlen(const char *__s)`, `#define INT_MAX __INT_MAX__`.
    pub detail: String,
    /// For a function: its parameters' names as the header writes them, `None` for one it
    /// leaves out.
    pub params: Option<Vec<Option<String>>>,
    pub file: PathBuf,
    /// Where the name is, from 1 as clang counts.
    pub line: u32,
    pub col: u32,
}

#[derive(Default, Debug)]
pub struct Catalog {
    pub decls: HashMap<String, CDecl>,
}

impl Catalog {
    /// What may follow `c.`, by name: all but the names C reserves for itself (`__x`, `_X`).
    pub fn public(&self) -> Vec<(&String, &CDecl)> {
        let mut out: Vec<(&String, &CDecl)> = self.decls.iter().filter(|(n, _)| !reserved(n)).collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        out
    }
}

fn reserved(name: &str) -> bool {
    let mut c = name.chars();
    c.next() == Some('_') && c.next().map(|d| d == '_' || d.is_ascii_uppercase()).unwrap_or(true)
}

/// A parameter's name as Uni shows it: `__s` is `s`.
pub fn param_name(name: &str) -> &str {
    let n = name.trim_start_matches('_');
    if n.is_empty() {
        name
    } else {
        n
    }
}

/// The headers' own files, which can change while the program is edited, with when each was
/// last changed.
type Stamps = Vec<(PathBuf, Option<SystemTime>)>;

struct Cached {
    headers: Vec<String>,
    dir: PathBuf,
    stamps: Stamps,
    catalog: Arc<Catalog>,
}

static CACHE: Mutex<Vec<Cached>> = Mutex::new(vec![]);

fn stamps(headers: &[String], dir: &Path) -> Stamps {
    headers.iter().map(|h| dir.join(h)).filter(|p| p.is_file()).map(|p| (p.clone(), std::fs::metadata(&p).and_then(|m| m.modified()).ok())).collect()
}

/// What `headers`, read from `include_dir`, declare. Empty when clang cannot read them: the
/// checker reports why.
pub fn catalog(headers: &[String], include_dir: &Path) -> Arc<Catalog> {
    let now = stamps(headers, include_dir);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.iter().find(|c| c.headers == headers && c.dir == include_dir && c.stamps == now) {
        return c.catalog.clone();
    }
    let catalog = Arc::new(read(headers, include_dir));
    cache.retain(|c| !(c.headers == headers && c.dir == include_dir));
    if cache.len() >= 4 {
        cache.remove(0);
    }
    cache.push(Cached { headers: headers.to_vec(), dir: include_dir.to_path_buf(), stamps: now, catalog: catalog.clone() });
    catalog
}

fn read(headers: &[String], include_dir: &Path) -> Catalog {
    let src: String = headers.iter().map(|h| format!("#include \"{}\"\n", h)).collect();
    let run = |args: &[&str]| {
        let mut cmd = crate::cimport::clang_command(include_dir);
        cmd.args(args).arg("-").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        child.stdin.take()?.write_all(src.as_bytes()).ok()?;
        Some(child)
    };
    // Both at once: a large framework takes a while to read.
    let dump = run(&["-fsyntax-only", "-ferror-limit=0", "-Xclang", "-ast-dump"]);
    let macros = run(&["-E", "-dD"]);
    let output = |c: Option<std::process::Child>| c.and_then(|c| c.wait_with_output().ok()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let (dump, macros) = (output(dump), output(macros));
    let mut out = Catalog::default();
    read_macros(&macros, include_dir, &mut out.decls);
    // A declaration is where a name is better found than the macro that may also stand for it.
    read_dump(&dump, include_dir, &mut out.decls);
    out
}

fn full_path(file: &str, dir: &Path) -> PathBuf {
    let p = PathBuf::from(file);
    if p.is_absolute() {
        p
    } else {
        dir.join(p)
    }
}

/// The object-like macros, each where it is last defined; one `#undef`ined is gone.
fn read_macros(text: &str, dir: &Path, out: &mut HashMap<String, CDecl>) {
    let mut file = String::new();
    let mut line = 0u32;
    for l in text.lines() {
        // A line marker, `# 50 "/usr/include/math.h" 3`: the next line is line 50 of that file.
        if let Some(rest) = l.strip_prefix("# ") {
            let mut parts = rest.splitn(2, ' ');
            if let (Some(n), Some(f)) = (parts.next().and_then(|n| n.parse::<u32>().ok()), parts.next()) {
                if let Some(f) = f.strip_prefix('"').and_then(|f| f.split('"').next()) {
                    file = f.to_string();
                    line = n;
                    continue;
                }
            }
        }
        if let Some(rest) = l.strip_prefix("#define ") {
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            let function_like = rest[name.len()..].starts_with('(');
            if !name.is_empty() && !function_like && !file.starts_with('<') {
                let value = rest[name.len()..].trim();
                let value = if value.len() > 80 { format!("{}…", &value[..value.char_indices().take_while(|(i, _)| *i < 80).last().map(|(i, c)| i + c.len_utf8()).unwrap_or(0)]) } else { value.to_string() };
                // The column is found in the header's own line, which may space it differently.
                out.insert(name.clone(), CDecl { kind: Kind::Constant, detail: format!("#define {} {}", name, value).trim_end().to_string(), params: None, file: full_path(&file, dir), line, col: 0 });
            } else if function_like {
                out.remove(&name);
            }
        } else if let Some(rest) = l.strip_prefix("#undef ") {
            out.remove(rest.trim());
        }
        line += 1;
    }
}

/// The locations a dump line gives, in order, follow on from each other: clang writes the
/// file only when it changes and the line only when it changes. This reads them from the part
/// of the line before its quoted types and strings, keeping `file` and `line` up to date, and
/// returns where the declaration's name is: the location after its range, `<...> col:12 name`.
fn track(text: &str, file: &mut String, line: &mut u32) -> Option<(u32, u32)> {
    let end = text.find(['\'', '"']).unwrap_or(text.len());
    let s = &text[..end];
    let b = s.as_bytes();
    let digits = |from: usize| -> (Option<u32>, usize) {
        let n = s[from..].bytes().take_while(|c| c.is_ascii_digit()).count();
        (s[from..from + n].parse().ok(), from + n)
    };
    let mut name_at = None;
    let mut i = 0;
    while i < b.len() {
        // A location starts after `<`, `, `, `> ` or `Spelling=`.
        let start = if b[i] == b'<' || b[i] == b'=' {
            i + 1
        } else if (b[i] == b',' || b[i] == b'>') && b.get(i + 1) == Some(&b' ') {
            i + 2
        } else {
            i += 1;
            continue;
        };
        let after_range = b[i] == b'>';
        i = start;
        let rest = &s[start..];
        let found = if rest.starts_with("line:") {
            let (l, j) = digits(start + 5);
            let (c, k) = if s[j..].starts_with(':') { digits(j + 1) } else { (None, j) };
            match (l, c) {
                (Some(l), Some(c)) => {
                    *line = l;
                    i = k;
                    Some((l, c))
                }
                _ => None,
            }
        } else if rest.starts_with("col:") {
            let (c, k) = digits(start + 4);
            i = k;
            c.map(|c| (*line, c))
        } else if rest.starts_with("invalid sloc") || rest.starts_with("<invalid sloc") {
            None
        } else {
            // `path:12:5`: the first `:N:N` that ends where a location does.
            let mut hit = None;
            for (q, _) in rest.match_indices(':') {
                let (l, j) = digits(start + q + 1);
                if l.is_none() || !s[j..].starts_with(':') {
                    continue;
                }
                let (c, k) = digits(j + 1);
                if c.is_some() && (k == s.len() || matches!(b[k], b',' | b'>' | b' ')) {
                    hit = Some((q, l.unwrap(), c.unwrap(), k));
                    break;
                }
            }
            match hit {
                Some((q, l, c, k)) => {
                    *file = rest[..q].to_string();
                    *line = l;
                    i = k;
                    Some((l, c))
                }
                None => None,
            }
        };
        if after_range && name_at.is_none() {
            name_at = found;
        }
    }
    name_at
}

/// `R (A, B)` with the parameters' names put in: `unsigned long strlen(const char *__s)`.
fn fn_detail(name: &str, ty: &str, params: &[Option<String>]) -> String {
    let ty = ty.replace(" __attribute__((noreturn))", "");
    let open = ty.rfind(')').and_then(|close| (0..close).rev().find(|o| ty.as_bytes()[*o] == b'(' && matching(&ty, *o) == Some(close)));
    let Some(open) = open.filter(|o| !ty[..*o].contains('(') && ty.ends_with(')')) else { return format!("{} {}", ty, name) };
    let ret = ty[..open].trim();
    let args = split_args(&ty[open + 1..ty.len() - 1]);
    let args: Vec<String> = args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let a = a.trim();
            match params.get(i).cloned().flatten() {
                Some(p) if a.contains("(*)") => a.replacen("(*)", &format!("(*{})", p), 1),
                Some(p) if a.ends_with('*') => format!("{}{}", a, p),
                Some(p) => format!("{} {}", a, p),
                None => a.to_string(),
            }
        })
        .collect();
    let sep = if ret.ends_with('*') { "" } else { " " };
    format!("{}{}{}({})", ret, sep, name, args.join(", "))
}

/// The declarations at the top of the headers: functions, variables, typedefs and the
/// constants of enums.
fn read_dump(dump: &str, dir: &Path, out: &mut HashMap<String, CDecl>) {
    let lines: Vec<&str> = dump.lines().collect();
    let mut files: Vec<String> = vec![];
    let mut file = String::new();
    let mut line = 0;
    // Each line's name location, as (file, line, column).
    let mut at: Vec<Option<(usize, u32, u32)>> = Vec::with_capacity(lines.len());
    for l in &lines {
        let col = node_col(l);
        let loc = track(&l[col..], &mut file, &mut line);
        let f = match files.iter().rposition(|x| *x == file) {
            Some(f) => f,
            None => {
                files.push(file.clone());
                files.len() - 1
            }
        };
        at.push(loc.map(|(l, c)| (f, l, c)));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, l) in lines.iter().enumerate() {
        if node_col(l) != 2 {
            continue;
        }
        let node = &l[2..];
        let words: Vec<&str> = node.split_whitespace().collect();
        let Some(&what) = words.first() else { continue };
        if words.contains(&"implicit") {
            continue;
        }
        let Some((f, ln, cl)) = at[i] else { continue };
        if files[f].starts_with('<') {
            continue;
        }
        let place = |name: &str, kind: Kind, detail: String, params: Option<Vec<Option<String>>>| (name.to_string(), CDecl { kind, detail, params, file: full_path(&files[f], dir), line: ln, col: cl });
        let mut found = vec![];
        match what {
            "FunctionDecl" | "VarDecl" | "TypedefDecl" => {
                let (Some(name), Some(ty)) = (decl_name(node), written_type(node)) else { continue };
                if name.contains(':') {
                    continue;
                }
                match what {
                    "FunctionDecl" => {
                        let mut params = vec![];
                        let mut j = i + 1;
                        while j < lines.len() && node_col(lines[j]) > 2 {
                            let c = node_col(lines[j]);
                            if c == 4 && lines[j][c..].starts_with("ParmVarDecl ") {
                                params.push(decl_name(&lines[j][c..]).filter(|n| !n.contains(':')).map(String::from));
                            }
                            j += 1;
                        }
                        found.push(place(name, Kind::Function, fn_detail(name, &ty, &params), Some(params)));
                    }
                    "VarDecl" => {
                        let kind = if ty.starts_with("const ") { Kind::Constant } else { Kind::Variable };
                        found.push(place(name, kind, format!("extern {} {}", ty, name), None));
                    }
                    _ => {
                        let kind = if ty.starts_with("enum ") { Kind::Enum } else { Kind::Struct };
                        found.push(place(name, kind, format!("typedef {} {}", ty, name), None));
                    }
                }
            }
            "EnumDecl" => {
                let mut j = i + 1;
                while j < lines.len() && node_col(lines[j]) > 2 {
                    let c = node_col(lines[j]);
                    if c == 4 && lines[j][c..].starts_with("EnumConstantDecl ") {
                        if let (Some(name), Some((f, ln, cl))) = (decl_name(&lines[j][c..]), at[j]) {
                            found.push((name.to_string(), CDecl { kind: Kind::Constant, detail: format!("enum constant {}", name), params: None, file: full_path(&files[f], dir), line: ln, col: cl }));
                        }
                    }
                    j += 1;
                }
            }
            _ => {}
        }
        // The first declaration, which is the one the header writes out in full.
        for (name, d) in found {
            if seen.insert(name.clone()) {
                out.insert(name, d);
            }
        }
    }
}

/// What a header says about the declaration whose name is at `line` and `col` (from 0): the
/// declaration itself, read on to the `;` or `{` that ends it, and the comment above it.
pub fn describe(text: &str, line: usize, col: usize) -> (String, String) {
    let lines: Vec<&str> = text.lines().collect();
    let Some(first) = lines.get(line) else { return (String::new(), String::new()) };
    // A declaration that starts on the line above: `int\nmain(void)`.
    let mut start = line;
    if col == 0 && !first.starts_with('#') && line > 0 {
        let above = lines[line - 1].trim_end();
        if !above.is_empty() && !above.ends_with([';', '}', '/', '\\']) && !above.starts_with('#') && !above.trim_start().starts_with("//") && !above.trim_start().starts_with('*') {
            start = line - 1;
        }
    }
    let mut decl: Vec<String> = vec![];
    for l in lines.iter().skip(start).take(8) {
        // Headers line up their columns with tabs: `size_t\t strlen(...)` reads as `size_t strlen(...)`.
        let indent = &l[..l.len() - l.trim_start().len()];
        decl.push(format!("{}{}", if decl.is_empty() { "" } else { indent }, l.split_whitespace().collect::<Vec<_>>().join(" ")));
        if l.starts_with("#define") && !l.trim_end().ends_with('\\') {
            break;
        }
        if l.contains(';') || l.contains('{') {
            break;
        }
    }
    let decl = decl.join("\n").split('{').next().unwrap_or("").trim_end().to_string();
    let mut comment = vec![];
    let mut i = start;
    while i > 0 {
        let l = lines[i - 1].trim();
        if let Some(c) = l.strip_prefix("//") {
            comment.push(c.trim_start_matches('/').trim().to_string());
            i -= 1;
        } else if l.ends_with("*/") {
            // A block comment, to the line where it opens.
            let mut block = vec![];
            while i > 0 {
                let l = lines[i - 1].trim();
                block.push(l);
                i -= 1;
                if l.starts_with("/*") {
                    break;
                }
            }
            for l in block {
                let l = l.trim_start_matches("/**").trim_start_matches("/*!").trim_start_matches("/*").trim_end_matches("*/").trim();
                let l = l.strip_prefix('*').map(|l| l.strip_prefix(' ').unwrap_or(l)).unwrap_or(l);
                comment.push(l.trim_end().to_string());
            }
            break;
        } else {
            break;
        }
    }
    comment.reverse();
    while comment.first().map(|c| c.is_empty()).unwrap_or(false) {
        comment.remove(0);
    }
    while comment.last().map(|c| c.is_empty()).unwrap_or(false) {
        comment.pop();
    }
    // A comment on the same line, after the declaration: `#define INT_MAX 2147483647 /* max value for an int */`.
    if comment.is_empty() {
        if let Some((_, c)) = first.split_once("/*") {
            comment.push(c.trim_end().trim_end_matches("*/").trim().to_string());
        } else if let Some((_, c)) = first.split_once("//") {
            comment.push(c.trim().to_string());
        }
    }
    let decl = match decl.find("/*") {
        Some(at) if !decl[..at].contains('\n') && decl[at..].trim_end().ends_with("*/") && !decl[at..].contains('\n') => decl[..at].trim_end().to_string(),
        _ => decl,
    };
    (decl, comment.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_follow_on() {
        let (mut file, mut line) = (String::new(), 0);
        assert_eq!(track("FunctionDecl 0x1 </usr/include/string.h:96:9, col:31> col:9 strlen 'unsigned long (const char *)'", &mut file, &mut line), Some((96, 9)));
        assert_eq!(file, "/usr/include/string.h");
        assert_eq!(track("ParmVarDecl 0x2 <col:23, col:35> col:35 __s 'const char *'", &mut file, &mut line), Some((96, 35)));
        assert_eq!(track("FunctionDecl 0x3 prev 0x4 <line:120:1, line:121:30> line:120:7 strdup 'char *(const char *)'", &mut file, &mut line), Some((120, 7)));
        assert_eq!(track("TypedefDecl 0x5 </My Headers/a b.h:3:1, col:20> col:20 size 'int'", &mut file, &mut line), Some((3, 20)));
        assert_eq!(file, "/My Headers/a b.h");
        assert_eq!(track("TypedefDecl 0x6 <<invalid sloc>> <invalid sloc> implicit __int128_t '__int128'", &mut file, &mut line), None);
        assert_eq!(file, "/My Headers/a b.h");
    }

    #[test]
    fn declarations_read_as_c() {
        let p = |n: &str| Some(n.to_string());
        assert_eq!(fn_detail("strlen", "unsigned long (const char *)", &[p("__s")]), "unsigned long strlen(const char *__s)");
        assert_eq!(fn_detail("strdup", "char *(const char *)", &[p("__s1")]), "char *strdup(const char *__s1)");
        assert_eq!(fn_detail("qsort", "void (void *, size_t, size_t, int (*)(const void *, const void *))", &[p("base"), p("n"), p("size"), p("cmp")]), "void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *))");
        assert_eq!(fn_detail("printf", "int (const char *, ...)", &[None]), "int printf(const char *, ...)");
        assert_eq!(fn_detail("exit", "void (int) __attribute__((noreturn))", &[p("status")]), "void exit(int status)");
        assert!(reserved("__x") && reserved("_X") && !reserved("x_") && !reserved("_x"));
    }

    #[test]
    fn headers_describe_declarations() {
        let h = "/* Returns the length\n * of a string. */\nsize_t\t strlen(const char *__s);\n#define INT_MAX 2147483647 /* max value for an int */\nint\nmain(void);\n";
        assert_eq!(describe(h, 2, 9), ("size_t strlen(const char *__s);".to_string(), "Returns the length\nof a string.".to_string()));
        assert_eq!(describe(h, 3, 8), ("#define INT_MAX 2147483647".to_string(), "max value for an int".to_string()));
        assert_eq!(describe(h, 5, 0).0, "int\nmain(void);");
    }
}
