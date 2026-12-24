//! The standard library's public API against the rules of docs/std/api-guidelines.md that can
//! be checked by machine. `uni doc --std` writes the search index of the documentation, which
//! holds every public item of every module written in Uni with its signature, as a reader of
//! the pages sees it; each test reads that index. A rule that has a good exception names it in
//! an allowance below, with the reason, so that a new exception is a decision and not an
//! accident. Deprecated items are left out: they keep the names they had.
//!
//! The network database clients are checked against §13/db-clients.
//!
//! `tests/std_api/stable.txt` holds the whole stable API, a line for each item, so that a pull
//! request that changes it shows the change (docs/stability.md).

#[allow(dead_code)]
#[path = "../src/json.rs"]
mod json;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// One public item: its path (`module.Type.member`), kind and signature.
#[derive(Debug, Clone)]
struct Item {
    path: String,
    kind: String,
    sig: String,
}

impl Item {
    fn module(&self) -> &str {
        self.path.split('.').next().unwrap()
    }

    /// The last part of the path.
    fn name(&self) -> &str {
        self.path.rsplit('.').next().unwrap()
    }

    /// The path without its last part: the module, or the type a member belongs to.
    fn parent(&self) -> &str {
        &self.path[..self.path.len() - self.name().len() - 1]
    }

    fn attrs(&self) -> Vec<&str> {
        self.sig.lines().filter_map(|l| l.strip_prefix('@')).collect()
    }

    fn has_attr(&self, a: &str) -> bool {
        self.attrs().contains(&a)
    }

    /// The signature without its attribute lines.
    fn decl(&self) -> &str {
        self.sig.lines().filter(|l| !l.starts_with('@')).last().unwrap_or("")
    }

    fn is_fn(&self) -> bool {
        self.kind == "function" || self.kind == "method"
    }

    fn is_async(&self) -> bool {
        self.decl().contains("async fn ")
    }

    /// For a function: its parameters, with `self` first for a method.
    fn params(&self) -> Vec<Param> {
        let d = self.decl();
        let open = d.find('(').unwrap();
        let close = matching(d, open);
        split_top(&d[open + 1..close]).iter().map(|p| Param::parse(p)).collect()
    }

    /// For a function: what it returns, `void` when nothing.
    fn ret(&self) -> String {
        let d = self.decl();
        let close = matching(d, d.find('(').unwrap());
        match d[close + 1..].trim().strip_prefix(':') {
            Some(r) => r.trim().to_string(),
            None => "void".to_string(),
        }
    }

    /// For a field: its type and its default.
    fn field(&self) -> (String, Option<String>) {
        let d = self.decl().trim_start_matches("pub ");
        let colon = d.find(':').unwrap();
        let rest = d[colon + 1..].trim();
        match rest.find(" = ") {
            Some(eq) => (rest[..eq].to_string(), Some(rest[eq + 3..].to_string())),
            None => (rest.to_string(), None),
        }
    }

    /// Whether it gives back a task: `async fn`, or `fn ...: Task<...>`.
    fn gives_task(&self) -> bool {
        self.is_async() || self.ret().starts_with("Task<")
    }

    /// What its caller finally gets: the result of the task for an async function.
    fn result(&self) -> String {
        let r = self.ret();
        match r.strip_prefix("Task<") {
            Some(inner) if !self.is_async() => inner[..inner.len() - 1].to_string(),
            _ => r,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Param {
    mode: String,
    name: String,
    ty: String,
    default: Option<String>,
}

impl Param {
    fn parse(p: &str) -> Param {
        let p = p.trim();
        let (mode, rest) = match p.split_once(' ') {
            Some((m, r)) if m == "own" || m == "mut" => (m.to_string(), r),
            _ => (String::new(), p),
        };
        if rest == "self" {
            return Param { mode, name: "self".to_string(), ty: String::new(), default: None };
        }
        let colon = rest.find(':').unwrap_or(rest.len());
        let name = rest[..colon].trim().to_string();
        let after = rest.get(colon + 1..).unwrap_or("").trim();
        let (ty, default) = match after.find(" = ") {
            Some(eq) => (after[..eq].to_string(), Some(after[eq + 3..].to_string())),
            None => (after.to_string(), None),
        };
        Param { mode, name, ty, default }
    }
}

/// The index of the bracket that closes the one at `open`.
fn matching(s: &str, open: usize) -> usize {
    let mut depth = 0;
    let mut quoted = false;
    for (i, c) in s.char_indices().skip_while(|(i, _)| *i < open) {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' | '<' | '{' if !quoted => depth += 1,
            ')' | ']' | '>' | '}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Splits at the commas that are not inside brackets or quotes.
fn split_top(s: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut depth, mut quoted, mut start) = (0i32, false, 0);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' | '<' | '{' if !quoted => depth += 1,
            ')' | ']' | '>' | '}' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(s[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() {
        out.push(s[start..].to_string());
    }
    out
}

/// Every public item of the standard library that is not deprecated.
fn items() -> &'static [Item] {
    static ITEMS: OnceLock<Vec<Item>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let out = root().join("compiler/target/tmp").join(format!("uni-std-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let o = Command::new(env!("CARGO_BIN_EXE_uni"))
            .args(["doc", "--std", "-o", out.to_str().unwrap()])
            .current_dir(root())
            .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
            .output()
            .expect("run uni doc");
        assert!(o.status.success(), "uni doc --std failed: {}", String::from_utf8_lossy(&o.stderr));
        let text = std::fs::read_to_string(out.join("search-index.json")).expect("read the search index");
        let _ = std::fs::remove_dir_all(&out);
        let index = json::parse(&text).expect("the index is JSON");
        let all: Vec<Item> = index
            .items()
            .iter()
            .filter(|e| e.get("k").str() != Some("module"))
            .map(|e| Item {
                path: e.get("n").str().unwrap().to_string(),
                kind: e.get("k").str().unwrap().to_string(),
                sig: e.get("s").str().unwrap_or("").to_string(),
            })
            .collect();
        assert!(all.len() > 1000, "the index holds only {} items", all.len());
        // A type that is deprecated takes its members with it.
        let gone: Vec<String> = all.iter().filter(|i| i.has_attr("deprecated")).map(|i| format!("{}.", i.path)).collect();
        all.into_iter().filter(|i| !i.has_attr("deprecated") && !gone.iter().any(|g| i.path.starts_with(g.as_str()))).collect()
    })
}

fn find<'a>(path: &str) -> Option<&'a Item> {
    items().iter().find(|i| i.path == path)
}

fn report(rule: &str, bad: Vec<String>) {
    assert!(bad.is_empty(), "{} (docs/std/api-guidelines.md):\n  {}", rule, bad.join("\n  "));
}

fn is_snake(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !s.starts_with(|c: char| c.is_ascii_digit())
}

fn is_pascal(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_uppercase()) && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_upper(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[test]
fn names_follow_their_case() {
    let mut bad = vec![];
    for i in items() {
        // A constructor, a static function that gives its own type, may be PascalCase as a
        // variant is (SPEC.md section 9.2): `Edges.All(Points(8))`.
        let owner = i.parent().rsplit('.').next().unwrap_or("");
        let constructor = i.kind == "method" && i.params().first().map(|p| p.name != "self").unwrap_or(true) && i.ret() == owner;
        let constructor = constructor || (i.kind == "method" && is_pascal(i.name()) && !i.decl().contains("(self") && i.decl().contains(&format!("): {}<", owner)));
        let ok = match i.kind.as_str() {
            "method" if constructor => is_snake(i.name()) || is_pascal(i.name()),
            "function" | "method" | "field" => is_snake(i.name()),
            "struct" | "enum" | "interface" | "type" | "variant" => is_pascal(i.name()),
            "constant" => is_upper(i.name()),
            _ => true,
        };
        if !ok {
            bad.push(format!("{} `{}`", i.kind, i.path));
        }
        if i.is_fn() {
            for p in i.params() {
                if p.name != "self" && !is_snake(&p.name) {
                    bad.push(format!("parameter `{}` of `{}`", p.name, i.path));
                }
            }
        }
    }
    report("functions, methods, fields and parameters are snake_case, types and variants PascalCase, constants UPPER_CASE", bad);
}

/// Async operations that have no `_blocking` version, and why.
const ASYNC_ONLY: &[(&str, &str)] = &[
    ("http.Server.serve", "a router's handlers are async"),
    ("http.Next.run", "middleware is async"),
    ("http.WebSocket.receive", "a WebSocket lives in async code"),
    ("http.WebSocket.send", "a WebSocket lives in async code"),
    ("http.WebSocket.send_bytes", "a WebSocket lives in async code"),
    ("http.WebSocket.ping", "a WebSocket lives in async code"),
    ("http.WebSocket.close", "a WebSocket lives in async code"),
    ("http.websocket", "a WebSocket lives in async code"),
    ("grpc.connect", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Client.unary", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Client.server_stream", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Call.next", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Call.cancel", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Server.serve", "a route's handlers are async"),
    ("grpc.Sender.send", "a server-streaming handler is async"),
    ("grpc.Client.client_stream", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Client.bidi_stream", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Call.send", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Call.close_send", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Call.close_and_receive", "a connection's frames are read by a task of its own, so its calls live in async code"),
    ("grpc.Receiver.next", "a client-streaming or bidirectional handler is async"),
];

#[test]
fn blocking_versions_pair_with_async_ones() {
    let by_path: HashMap<&str, &Item> = items().iter().map(|i| (i.path.as_str(), i)).collect();
    let mut bad = vec![];
    for i in items().iter().filter(|i| i.is_fn()) {
        let blocking = i.has_attr("blocking");
        if let Some(base) = i.name().strip_suffix("_blocking") {
            if !blocking {
                bad.push(format!("`{}` ends in `_blocking` but is not `@blocking`", i.path));
            }
            let twin = format!("{}.{}", i.parent(), base);
            match by_path.get(twin.as_str()) {
                None => bad.push(format!("`{}` has no async `{}`", i.path, base)),
                Some(a) if !a.gives_task() || a.has_attr("blocking") => bad.push(format!("`{}` is not async, so `{}` should not end in `_blocking`", twin, i.path)),
                Some(a) => {
                    // The same parameters, apart from a callback that gives a task.
                    let norm = |ps: Vec<Param>| -> Vec<(String, String, Option<String>)> {
                        ps.into_iter().map(|p| (p.name, p.ty.replace("Task<", "<").replace(": <", ": ").replace("own ", ""), p.default)).collect()
                    };
                    let (pa, pb) = (norm(a.params()), norm(i.params()));
                    let names = |ps: &[(String, String, Option<String>)]| ps.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
                    if names(&pa) != names(&pb) || pa.iter().zip(&pb).any(|(x, y)| x.2 != y.2 || (!y.1.starts_with("fn(") && x.1 != y.1)) {
                        bad.push(format!("`{}` and `{}` take different parameters", twin, i.path));
                    }
                    if a.result() != i.ret() {
                        bad.push(format!("`{}` gives `{}` but `{}` gives `{}`", twin, a.result(), i.path, i.ret()));
                    }
                }
            }
        } else if i.gives_task() {
            let twin = format!("{}_blocking", i.path);
            if !by_path.contains_key(twin.as_str()) && !ASYNC_ONLY.iter().any(|(p, _)| *p == i.path) && i.kind != "type" {
                bad.push(format!("`{}` is async and has no `{}_blocking`", i.path, i.name()));
            }
        }
    }
    report("an async operation has a `@blocking` version named `x_blocking`, with the same parameters, and only such a version ends in `_blocking`", bad);
}

/// Methods that give a `bool` without being a yes-or-no question about their value.
const NOT_PREDICATES: &[(&str, &str)] = &[("random.Rng.coin", "a random value, not a question"), ("http.Request.keep_alive", "named after the HTTP header it reads"), ("protobuf.Field.boolean", "reads a `bool` field, as `int64` reads an `int64` one")];

#[test]
fn questions_start_with_is_or_has() {
    let mut bad = vec![];
    for i in items().iter().filter(|i| i.is_fn()) {
        let ps = i.params();
        let only_self = i.kind == "method" && ps.len() == 1;
        let asks = ["is_", "has_", "can_", "try_"].iter().any(|p| i.name().starts_with(p));
        if only_self && i.ret() == "bool" && !asks && !NOT_PREDICATES.iter().any(|(p, _)| *p == i.path) {
            bad.push(format!("`{}` answers yes or no, so it starts with `is_` or `has_`", i.path));
        }
        if i.name().starts_with("is_") && i.result() != "bool" {
            bad.push(format!("`{}` starts with `is_` but gives `{}`", i.path, i.result()));
        }
    }
    report("a method that answers yes or no starts with `is_` or `has_`, and an `is_` function gives `bool`", bad);
}

#[test]
fn parsing_and_conversions_have_their_result_types() {
    let mut bad = vec![];
    for i in items().iter().filter(|i| i.is_fn()) {
        let n = i.name();
        if (n == "parse" || n.starts_with("parse_")) && !n.ends_with("_or_exit") && !i.result().starts_with("Result<") {
            bad.push(format!("`{}` parses, so it gives a `Result`, not `{}`", i.path, i.result()));
        }
        if n.starts_with("as_") && i.kind == "method" && !i.ret().ends_with('?') {
            bad.push(format!("`{}` is an `as_` view, so it gives an optional, not `{}`", i.path, i.ret()));
        }
    }
    report("`parse` gives a `Result`; an `as_` method gives an optional, and one that can fail is a `to_` method", bad);
}

/// Durations that are not in milliseconds, and why.
const NOT_MILLISECONDS: &[(&str, &str)] = &[
    ("mongodb.IndexOptions.expire_after_seconds", "MongoDB's own option, in seconds"),
    ("redis.Client.expire", "Redis's EXPIRE, in seconds; `set` takes `px` for milliseconds"),
    ("redis.Client.expire_blocking", "Redis's EXPIRE, in seconds"),
];

#[test]
fn time_limits_are_milliseconds() {
    let mut bad = vec![];
    let mut check = |owner: &str, name: &str, ty: &str| {
        if NOT_MILLISECONDS.iter().any(|(p, _)| *p == owner) {
            return;
        }
        if name.contains("timeout") && !(name == "timeout_ms" || name.ends_with("_timeout_ms")) {
            bad.push(format!("`{}` in `{}` is a time limit, so it is `timeout_ms` or ends in `_timeout_ms`", name, owner));
        }
        if (name.ends_with("_ms") || name == "ms") && ty != "i64" {
            bad.push(format!("`{}` in `{}` is milliseconds, so it is `i64`, not `{}`", name, owner, ty));
        }
        if name.ends_with("_secs") || name.ends_with("seconds") || name.ends_with("_sec") {
            bad.push(format!("`{}` in `{}` is in seconds; durations are in milliseconds, `_ms`", name, owner));
        }
    };
    for i in items() {
        if i.kind == "field" {
            let (ty, _) = i.field();
            check(&i.path, i.name(), &ty);
        } else if i.is_fn() {
            for p in i.params().iter().filter(|p| p.name != "self") {
                check(&i.path, &p.name, &p.ty);
            }
        }
    }
    report("a duration is an `i64` of milliseconds ending in `_ms`, and a time limit is `timeout_ms` or `x_timeout_ms`", bad);
}

#[test]
fn bytes_go_in_as_slices_and_text_as_str() {
    let mut bad = vec![];
    for i in items().iter().filter(|i| i.is_fn()) {
        for p in i.params().iter().filter(|p| p.name != "self" && p.mode != "own" && p.mode != "mut") {
            if p.ty == "List<u8>" {
                bad.push(format!("`{}` of `{}` takes bytes, so it is `[u8]`", p.name, i.path));
            }
            if p.ty == "String" {
                bad.push(format!("`{}` of `{}` takes text, so it is `str`", p.name, i.path));
            }
        }
        if i.result().contains("[u8]") && !i.result().contains("[u8;") {
            bad.push(format!("`{}` gives bytes, so it gives `List<u8>`, which the caller owns", i.path));
        }
    }
    report("bytes are taken as `[u8]` and given as `List<u8>`; text is taken as `str`", bad);
}

/// `close` methods that do not take the value, and why.
const CLOSE_IN_PLACE: &[(&str, &str)] = &[("process.Pipe.close", "a pipe is a field of its `Child`, closed in place")];

#[test]
fn close_takes_the_value() {
    let mut bad = vec![];
    for i in items().iter().filter(|i| i.kind == "method" && (i.name() == "close" || i.name() == "close_blocking")) {
        let own = i.params().first().is_some_and(|p| p.name == "self" && p.mode == "own");
        if !own && !CLOSE_IN_PLACE.iter().any(|(p, _)| *p == i.path) {
            bad.push(format!("`{}` does not take `own self`", i.path));
        }
    }
    report("`close` takes the value (`own self`), so it cannot be used afterwards", bad);
}

#[test]
fn modules_that_connect_tell_a_timeout() {
    let mut bad = vec![];
    let mut modules: Vec<&str> = items().iter().filter(|i| i.kind == "function" && i.name() == "connect").map(|i| i.module()).collect();
    modules.dedup();
    for m in modules {
        match find(&format!("{}.is_timeout", m)) {
            Some(f) if f.decl().contains("(e: Error): bool") => {}
            _ => bad.push(format!("`{}` connects but has no `{}.is_timeout(e: Error): bool`", m, m)),
        }
    }
    report("a module that waits on the network has `is_timeout(e: Error): bool`", bad);
}

// §13/db-clients
#[test]
fn database_clients_are_alike() {
    let clients = ["postgres", "mysql", "redis", "mongodb"];
    let mut bad = vec![];
    for m in clients {
        for f in ["connect", "connect_blocking", "connect_with", "connect_with_blocking", "parse_url", "is_timeout"] {
            if find(&format!("{}.{}", m, f)).is_none() {
                bad.push(format!("`{}.{}` is missing", m, f));
            }
        }
        if m != "redis" && find(&format!("{}.is_duplicate_key", m)).is_none() {
            bad.push(format!("`{}.is_duplicate_key` is missing", m));
        }
        match find(&format!("{}.parse_url", m)) {
            Some(p) if p.ret() == "Result<Config>" => {}
            _ => bad.push(format!("`{}.parse_url` does not give `Result<Config>`", m)),
        }
        let handle = match find(&format!("{}.connect", m)) {
            Some(c) => c.result().trim_start_matches("Result<").trim_end_matches('>').to_string(),
            None => continue,
        };
        for f in ["ping", "ping_blocking", "close"] {
            if find(&format!("{}.{}.{}", m, handle, f)).is_none() {
                bad.push(format!("`{}.{}.{}` is missing", m, handle, f));
            }
        }
    }
    // The fields that mean the same are named, typed and set alike.
    let shared: &[(&str, Option<&str>)] = &[
        ("user", None),
        ("password", None),
        ("tls", None),
        ("ca_file", None),
        ("connect_timeout_ms", Some("10000")),
        ("timeout_ms", None),
        ("max_connections", Some("10")),
        ("acquire_timeout_ms", Some("30000")),
        ("idle_timeout_ms", Some("600000")),
        ("max_lifetime_ms", Some("3600000")),
    ];
    for (field, default) in shared {
        let mut types = vec![];
        for m in clients {
            match find(&format!("{}.Config.{}", m, field)) {
                None => bad.push(format!("`{}.Config` has no field `{}`", m, field)),
                Some(f) => {
                    let (ty, d) = f.field();
                    if let (Some(want), Some(got)) = (default, &d) {
                        if want != got {
                            bad.push(format!("`{}.Config.{}` defaults to {}, the others to {}", m, field, got, want));
                        }
                    }
                    types.push((m, ty));
                }
            }
        }
        if types.windows(2).any(|w| w[0].1 != w[1].1) {
            bad.push(format!("`Config.{}` has different types: {:?}", field, types));
        }
        if *field == "tls" && types.iter().any(|t| t.1 != "net.TlsMode") {
            bad.push(format!("`Config.tls` is not a `net.TlsMode`: {:?}", types));
        }
    }
    report("the network database clients are made alike (SPEC.md §13/db-clients)", bad);
}

/// An allowance for an item that is gone, or that keeps the rule after all, is taken out, so
/// that the lists stay the exceptions there are.
/// The names of the experimental modules, from the JSON that `uni doc --std` writes.
fn experimental_modules() -> Vec<String> {
    let out = root().join("compiler/target/tmp").join(format!("uni-std-api-json-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let o = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["doc", "--std", "--format", "json", "-o", out.to_str().unwrap()])
        .current_dir(root())
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni doc");
    assert!(o.status.success(), "uni doc --std failed: {}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(out.join("docs.json")).expect("read docs.json");
    let _ = std::fs::remove_dir_all(&out);
    let docs = json::parse(&text).expect("docs.json is JSON");
    let names: Vec<String> = docs
        .get("modules")
        .items()
        .iter()
        .filter(|m| m.get("experimental").text() == "true")
        .map(|m| m.get("name").str().unwrap().to_string())
        .collect();
    assert!(names.iter().any(|n| n == "ui"), "`ui` is experimental: {:?}", names);
    names
}

/// The stable API is what `stable.txt` says. After 1.0 a line of it may be added but never
/// changed or taken away (docs/stability.md); before 1.0 a change is a break to write down.
/// `UNI_UPDATE_API=1 cargo test --release --test std_api stable_api` writes the file again.
#[test]
fn stable_api_is_as_recorded() {
    let file = root().join("compiler/tests/std_api/stable.txt");
    let experimental = experimental_modules();
    let of_experimental = |path: &str| experimental.iter().any(|m| path.strip_prefix(m.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('.')));
    let mut now: Vec<String> = items()
        .iter()
        .filter(|i| !of_experimental(&i.path) && !i.has_attr("experimental"))
        .map(|i| format!("{} {}: {}", i.kind, i.path, i.sig.split_whitespace().collect::<Vec<_>>().join(" ")).trim_end().trim_end_matches(':').to_string())
        .collect();
    now.sort();
    now.dedup();
    if std::env::var_os("UNI_UPDATE_API").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, now.join("\n") + "\n").unwrap();
        return;
    }
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let recorded: Vec<&str> = text.lines().collect();
    let gone: Vec<&str> = recorded.iter().filter(|l| !now.iter().any(|n| n == *l)).copied().collect();
    let new: Vec<&String> = now.iter().filter(|n| !recorded.contains(&n.as_str())).collect();
    assert!(
        gone.is_empty() && new.is_empty(),
        "the stable API of the standard library is not what compiler/tests/std_api/stable.txt records.\n\n\
         Changed or removed ({}), which breaks programs that use it:\n{}\n\nNew ({}):\n{}\n\n\
         If this is meant, run `UNI_UPDATE_API=1 cargo test --release --test std_api stable_api` and commit\n\
         the file; a change or removal also needs a decision record (docs/stability.md).",
        gone.len(),
        gone.iter().map(|l| format!("- {}", l)).collect::<Vec<_>>().join("\n"),
        new.len(),
        new.iter().map(|l| format!("+ {}", l)).collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn allowances_are_still_needed() {
    let mut bad = vec![];
    for (p, _) in ASYNC_ONLY {
        match find(p) {
            None => bad.push(format!("ASYNC_ONLY names `{}`, which is gone", p)),
            Some(i) if !i.gives_task() || find(&format!("{}_blocking", p)).is_some() => bad.push(format!("ASYNC_ONLY names `{}`, which needs no allowance", p)),
            _ => {}
        }
    }
    for (p, _) in NOT_PREDICATES.iter().chain(CLOSE_IN_PLACE).chain(NOT_MILLISECONDS) {
        if find(p).is_none() {
            bad.push(format!("an allowance names `{}`, which is gone", p));
        }
    }
    report("every allowance in compiler/tests/std_api.rs is for an item that needs it", bad);
}

#[test]
fn the_signature_parser_reads_what_it_is_given() {
    let f = Item { path: "m.T.x_blocking".into(), kind: "method".into(), sig: "@blocking\npub fn x_blocking<T>(self, own body: fn(Tx): Result<T>, sep: str = \", \"): Result<T>".into() };
    assert!(f.has_attr("blocking") && !f.is_async());
    assert_eq!(f.params().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["self", "body", "sep"]);
    assert_eq!(f.params()[2].default.as_deref(), Some("\", \""));
    assert_eq!(f.ret(), "Result<T>");
    assert_eq!(f.parent(), "m.T");
    let t = Item { path: "m.del".into(), kind: "function".into(), sig: "pub fn del(keys: [str]): Task<Result<i64>>".into() };
    assert!(t.gives_task() && t.result() == "Result<i64>");
    let d = Item { path: "m.C.port".into(), kind: "field".into(), sig: "pub port: i64 = 5432".into() };
    assert_eq!(d.field(), ("i64".to_string(), Some("5432".to_string())));
}
