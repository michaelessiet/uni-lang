//! The language server: `uni lsp` is started, sent the requests an editor would send, and
//! its answers are checked against the examples.

#[allow(dead_code)]
#[path = "../src/json.rs"]
mod json;

use json::{obj, Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: i64,
    /// Notifications received while waiting for answers.
    notes: Vec<Json>,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn uri(p: &Path) -> String {
    format!("file://{}", p.canonicalize().unwrap().display())
}

/// The position of the `nth` occurrence of `needle` in `text`, moved `skip` characters in.
fn at(text: &str, needle: &str, nth: usize, skip: usize) -> Json {
    let mut i = 0;
    for n in 0..=nth {
        i = text[if n == 0 { 0 } else { i + 1 }..].find(needle).map(|x| x + if n == 0 { 0 } else { i + 1 }).unwrap_or_else(|| panic!("`{}` is not in the text", needle));
    }
    i += skip;
    let line = text[..i].matches('\n').count();
    let col = i - text[..i].rfind('\n').map(|x| x + 1).unwrap_or(0);
    obj([("line", line.into()), ("character", col.into())])
}

impl Client {
    fn start() -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_uni")).arg("lsp").current_dir(root()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut c = Client { child, stdin, stdout, next: 0, notes: vec![] };
        let r = c.request("initialize", obj([("capabilities", obj([]))]));
        assert!(r.get("capabilities").get("hoverProvider") == &Json::Bool(true), "{:?}", r);
        c.notify("initialized", obj([]));
        c
    }

    fn send(&mut self, m: Json) {
        let body = m.text();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.stdin.flush().unwrap();
    }

    fn read(&mut self) -> Json {
        let mut n = 0;
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "the server stopped");
            let line = line.trim();
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                n = v.trim().parse().unwrap();
            }
        }
        let mut body = vec![0u8; n];
        self.stdout.read_exact(&mut body).unwrap();
        json::parse(std::str::from_utf8(&body).unwrap()).expect("the server sent JSON")
    }

    fn request(&mut self, method: &str, params: Json) -> Json {
        self.next += 1;
        let id = self.next;
        self.send(obj([("jsonrpc", "2.0".into()), ("id", id.into()), ("method", method.into()), ("params", params)]));
        loop {
            let m = self.read();
            if m.get("id").int() == Some(id) {
                assert!(m.get("error").is_null(), "{} failed: {:?}", method, m.get("error"));
                return m.get("result").clone();
            }
            self.notes.push(m);
        }
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.send(obj([("jsonrpc", "2.0".into()), ("method", method.into()), ("params", params)]));
    }

    fn open(&mut self, path: &Path) -> (Json, String) {
        let text = std::fs::read_to_string(path).unwrap();
        let doc = obj([("uri", uri(path).into())]);
        self.notify("textDocument/didOpen", obj([("textDocument", obj([("uri", uri(path).into()), ("text", text.as_str().into())]))]));
        (doc, text)
    }

    fn change(&mut self, doc: &Json, text: &str) {
        self.notify("textDocument/didChange", obj([("textDocument", doc.clone()), ("contentChanges", vec![obj([("text", text.into())])].into())]));
    }

    /// The errors last sent for a file. The server sends the errors of what changed before
    /// it answers a request, so one request is enough to be up to date.
    fn diagnostics(&mut self, path: &Path) -> Vec<Json> {
        self.request("workspace/symbol", obj([("query", "\u{1}".into())]));
        let want = uri(path);
        self.notes
            .iter()
            .rev()
            .find(|n| n.get("method").str() == Some("textDocument/publishDiagnostics") && n.get("params").get("uri").str() == Some(&want))
            .map(|n| n.get("params").get("diagnostics").items().to_vec())
            .unwrap_or_else(|| panic!("no errors were sent for {}", path.display()))
    }

    fn at(&mut self, method: &str, doc: &Json, position: Json) -> Json {
        self.request(method, obj([("textDocument", doc.clone()), ("position", position)]))
    }
}

fn labels(items: &Json) -> Vec<String> {
    items.items().iter().map(|i| i.get("label").str().unwrap_or("").to_string()).collect()
}

/// The files a set of edits touches, with how many edits each gets.
fn edit_counts(edit: &Json) -> Vec<(String, usize)> {
    let Json::Obj(changes) = edit.get("changes") else { panic!("no changes: {:?}", edit) };
    let mut out: Vec<(String, usize)> = changes.iter().map(|(k, v)| (k.rsplit('/').next().unwrap().to_string(), v.items().len())).collect();
    out.sort();
    out
}

#[test]
fn hover_definition_and_references() {
    let mut c = Client::start();
    let api = root().join("examples/24_notes_service/web/api.uni");
    let (doc, text) = c.open(&api);
    // A method of a type from another file.
    let h = c.at("textDocument/hover", &doc, at(&text, "app.store.create", 0, 11));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nasync fn Store.create(self, author: str, draft: Draft): Result<Note>\n```\n\nA new note, with its tags, in one transaction."));
    let d = c.at("textDocument/definition", &doc, at(&text, "app.store.create", 0, 11));
    assert!(d.get("uri").str().unwrap().ends_with("/examples/24_notes_service/notes/store.uni"), "{:?}", d);
    let store = std::fs::read_to_string(root().join("examples/24_notes_service/notes/store.uni")).unwrap();
    assert_eq!(d.get("range").get("start"), &at(&store, "fn create(", 0, 3));
    // A local: its type, and how it is passed.
    let h = c.at("textDocument/hover", &doc, at(&text, "const user = user_of", 0, 6));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nconst user: String\n```"));
    // Into the standard library, which is written out to be looked at.
    let d = c.at("textDocument/definition", &doc, at(&text, "http.json(", 0, 6));
    let std_file = d.get("uri").str().unwrap().strip_prefix("file://").unwrap().to_string();
    assert!(std_file.ends_with("/http.uni") && std::fs::read_to_string(&std_file).unwrap().contains("pub fn json("), "{:?}", d);
    // Every use of a function in its file, with the comment above it on hover.
    let refs = c.request("textDocument/references", obj([("textDocument", doc.clone()), ("position", at(&text, "fn error_json", 0, 5)), ("context", obj([("includeDeclaration", true.into())]))]));
    assert_eq!(refs.items().len(), text.matches("error_json(").count());
    let h = c.at("textDocument/hover", &doc, at(&text, "fn guard", 0, 4));
    let shown = h.get("contents").get("value").str().unwrap();
    assert!(shown.starts_with("```uni\nasync fn guard(") && shown.contains("Middleware"), "{}", shown);
}

/// A field and a method with one name: `c.count` is the field, `c.count()` the method.
#[test]
fn field_and_method_of_one_name() {
    let mut c = Client::start();
    let file = root().join("compiler/tests/programs/field_method_same_name.uni");
    let (doc, text) = c.open(&file);
    let d = c.at("textDocument/definition", &doc, at(&text, "print(c.count)", 0, 8));
    assert_eq!(d.get("range").get("start"), &at(&text, "count: i64", 0, 0));
    let d = c.at("textDocument/definition", &doc, at(&text, "print(c.count())", 0, 8));
    assert_eq!(d.get("range").get("start"), &at(&text, "fn count(", 0, 3));
    let h = c.at("textDocument/hover", &doc, at(&text, "print(c.count())", 0, 8));
    assert!(h.get("contents").get("value").str().unwrap().contains("fn Counter.count(self): i64"), "{:?}", h);
}

#[test]
fn method_type_arguments() {
    let mut c = Client::start();
    let store = root().join("examples/24_notes_service/notes/store.uni");
    let (doc, text) = c.open(&store);
    // A generic method shows its type parameter; written out, the type arguments come between
    // the name and the parentheses.
    let t = text.replacen("n.id = await self.db.transaction(", "n.id = await self.db.transaction<i64>(", 1);
    c.change(&doc, &t);
    assert!(c.diagnostics(&store).is_empty());
    let want = "async fn Database.transaction<T>(self, own body: fn(Tx): Task<Result<T>>): Result<T>";
    let h = c.at("textDocument/hover", &doc, at(&t, "transaction<i64>", 0, 3));
    let shown = h.get("contents").get("value").str().unwrap();
    assert!(shown.starts_with(&format!("```uni\n{}\n```", want)), "{}", shown);
    let s = c.at("textDocument/signatureHelp", &doc, at(&t, "transaction<i64>(async", 0, 17));
    assert_eq!(s.get("signatures").items()[0].get("label").str(), Some(want));
    assert_eq!(s.get("activeParameter").int(), Some(0));
}

#[test]
fn rename_across_files() {
    let mut c = Client::start();
    let store = root().join("examples/24_notes_service/notes/store.uni");
    let (doc, text) = c.open(&store);
    // A method used from another file.
    let e = c.request("textDocument/rename", obj([("textDocument", doc.clone()), ("position", at(&text, "fn create(", 0, 4)), ("newName", "add".into())]));
    assert_eq!(edit_counts(&e), vec![("api.uni".to_string(), 1), ("store.uni".to_string(), 1)]);
    // A type: its declaration, its uses in types and literals, and the imports that name it.
    let e = c.request("textDocument/rename", obj([("textDocument", doc.clone()), ("position", at(&text, "struct Store", 0, 8)), ("newName", "Shelf".into())]));
    let counts = edit_counts(&e);
    assert!(counts.iter().any(|(f, n)| f == "api.uni" && *n >= 2) && counts.iter().any(|(f, n)| f == "store.uni" && *n >= 2), "{:?}", counts);
    // A field.
    let e = c.request("textDocument/rename", obj([("textDocument", doc.clone()), ("position", at(&text, "    db: sqlite.Database", 0, 5)), ("newName", "database".into())]));
    assert_eq!(edit_counts(&e).len(), 1);
    assert!(edit_counts(&e)[0].1 >= 2);
    // What is not a name is refused, and so is the standard library.
    c.next += 1;
    let id = c.next;
    c.send(obj([("jsonrpc", "2.0".into()), ("id", id.into()), ("method", "textDocument/rename".into()), ("params", obj([("textDocument", doc.clone()), ("position", at(&text, "fn create(", 0, 4)), ("newName", "not a name".into())]))]));
    let answer = loop {
        let m = c.read();
        if m.get("id").int() == Some(id) {
            break m;
        }
    };
    assert!(answer.get("error").get("message").str().unwrap().contains("is not a name"));
}

#[test]
fn completion_and_signatures() {
    let mut c = Client::start();
    let api = root().join("examples/24_notes_service/web/api.uni");
    let (doc, text) = c.open(&api);
    let anchor = "    const user = user_of(req, app) ?? \"\".copy()\n    match draft_of";
    let typed = |line: &str| text.replacen(anchor, &anchor.replacen("\n    match", &format!("\n    {}\n    match", line), 1), 1);
    // After a dot, with nothing typed yet: the fields of a struct behind a handle.
    let t = typed("app.");
    c.change(&doc, &t);
    let items = c.at("textDocument/completion", &doc, at(&t, "    app.\n", 0, 8));
    assert_eq!(labels(&items), ["store", "hub", "secret", "copy"]);
    // Fields and methods, methods with their parameters to fill in.
    let t = typed("app.store.cr");
    c.change(&doc, &t);
    let items = c.at("textDocument/completion", &doc, at(&t, "app.store.cr\n", 0, 12));
    let create = items.items().iter().find(|i| i.get("label").str() == Some("create")).expect("`create` is offered");
    assert_eq!(create.get("insertText").str(), Some("create(${1:author}, ${2:draft})"));
    assert_eq!(create.get("detail").str(), Some("async fn Store.create(self, author: str, draft: Draft): Result<Note>"));
    // `Store` is from another module: its fields without `pub` are not offered.
    assert!(labels(&items).contains(&"get".to_string()) && !labels(&items).contains(&"db".to_string()), "{:?}", labels(&items));
    // A module's public items, and a built-in type's methods.
    let t = typed("http.");
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "    http.\n", 0, 9)));
    assert!(items.contains(&"json".to_string()) && items.contains(&"Router".to_string()) && !items.contains(&"split_path".to_string()), "{:?}", items);
    let t = typed("user.");
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "    user.\n", 0, 9)));
    assert!(items.contains(&"starts_with".to_string()) && items.contains(&"len".to_string()), "{:?}", items);
    // Names in scope: locals and parameters first, then the file's own, then keywords.
    let t = typed("us");
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "    us\n", 0, 6)));
    assert_eq!(&items[..3], ["user", "app", "req"]);
    assert!(items.contains(&"error_json".to_string()) && items.contains(&"http".to_string()) && items.contains(&"while".to_string()));
    // Module paths after `import`.
    let t = text.replacen("import ", "import \nimport ", 1);
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "import \n", 0, 7)));
    assert!(items.contains(&"json".to_string()) && items.contains(&"notes".to_string()), "{:?}", items);
    // The signature while the arguments are typed, on a line that does not parse yet.
    let t = typed("error_json(404, ");
    c.change(&doc, &t);
    let s = c.at("textDocument/signatureHelp", &doc, at(&t, "    error_json(404, \n", 0, 20));
    assert_eq!(s.get("signatures").items()[0].get("label").str(), Some("fn error_json(status: i64, message: str): Response"));
    assert_eq!(s.get("activeParameter").int(), Some(1));
}

#[test]
fn errors_as_you_type() {
    let mut c = Client::start();
    let store = root().join("examples/24_notes_service/notes/store.uni");
    let api = root().join("examples/24_notes_service/web/api.uni");
    let (doc, text) = c.open(&store);
    assert!(c.diagnostics(&store).is_empty());
    // A half-typed line: the syntax error is reported, alone, and the rest of the file is
    // still understood.
    let t = text.replacen("fn create(", "fn create(( ", 1);
    c.change(&doc, &t);
    let started = std::time::Instant::now();
    let d = c.diagnostics(&store);
    let took = started.elapsed();
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("E0001"));
    assert_eq!(d[0].get("range").get("start"), &at(&t, "fn create(( ", 0, 10));
    assert!(took.as_millis() < 2000, "errors took {:?}", took);
    let h = c.at("textDocument/hover", &doc, at(&t, "fn count(", 0, 4));
    assert!(h.get("contents").get("value").str().unwrap().contains("fn Store.count(self): Result<i64>"), "{:?}", h);
    // A type error, with where the other half of it is.
    let t = text.replacen("    pub async fn count(self): Result<i64> {", "    pub async fn count(self): Result<i64> {\n        const wrong: i64 = self.db", 1);
    c.change(&doc, &t);
    let d = c.diagnostics(&store);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("E0101"));
    assert!(d[0].get("message").str().unwrap().starts_with("expected `i64`, found `Database`"), "{:?}", d);
    // A warning is shown as one.
    let t = text.replacen("    pub async fn count(self): Result<i64> {", "    pub async fn count(self): Result<i64> {\n        print(\"\\\\d{4}\")", 1);
    c.change(&doc, &t);
    let d = c.diagnostics(&store);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("W0001"));
    assert_eq!(d[0].get("severity"), &Json::from(2i64));
    // An error in one file caused by a change in another: removing a method breaks its caller.
    let t = text.replacen("pub async fn create(", "pub async fn created(", 1);
    c.change(&doc, &t);
    assert!(c.diagnostics(&store).is_empty());
    let d = c.diagnostics(&api);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert!(d[0].get("message").str().unwrap().contains("`create`"), "{:?}", d);
    // Fixed again: every file is clear.
    c.change(&doc, &text);
    assert!(c.diagnostics(&api).is_empty() && c.diagnostics(&store).is_empty());
}

#[test]
fn fixes_formatting_and_structure() {
    let dir = std::env::temp_dir().join(format!("uni-lsp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shapes.uni");
    let text = "struct Shape {\n    sideCount: i64\n}\n\nfn area(s: Shape): i64 {\n    const total = s.sideCount * 2\n    return total\n}\n\nfn main() {\n    print(area(Shape { sideCount: 4 }))\n}\n";
    std::fs::write(&file, text).unwrap();
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    // A naming error comes with a fix that renames every use; it is safe, so preferred.
    let d = c.diagnostics(&file);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("E0003"));
    let whole = obj([("start", obj([("line", 0i64.into()), ("character", 0i64.into())])), ("end", obj([("line", 99i64.into()), ("character", 0i64.into())]))]);
    let actions = c.request("textDocument/codeAction", obj([("textDocument", doc.clone()), ("range", whole), ("context", obj([("diagnostics", Json::Arr(vec![]))]))]));
    assert_eq!(actions.items().len(), 1, "{:?}", actions);
    assert_eq!(actions.items()[0].get("isPreferred"), &Json::Bool(true));
    assert_eq!(edit_counts(actions.items()[0].get("edit")), vec![("shapes.uni".to_string(), 3)]);
    // Formatting gives the whole document as `uni fmt` would write it.
    let messy = text.replace("const total = s.sideCount * 2", "const   total=s.sideCount*2");
    c.change(&doc, &messy);
    let edits = c.request("textDocument/formatting", obj([("textDocument", doc.clone()), ("options", obj([]))]));
    assert_eq!(edits.items()[0].get("newText").str(), Some(text));
    c.change(&doc, text);
    // The outline, the inferred types, the folds and the highlighting.
    let symbols = c.request("textDocument/documentSymbol", obj([("textDocument", doc.clone())]));
    assert_eq!(symbols.items().iter().map(|s| s.get("name").str().unwrap()).collect::<Vec<_>>(), ["Shape", "area", "main"]);
    assert_eq!(symbols.items()[0].get("children").items()[0].get("name").str(), Some("sideCount"));
    let hints = c.request("textDocument/inlayHint", obj([("textDocument", doc.clone())]));
    assert_eq!(hints.items().len(), 1);
    assert_eq!(hints.items()[0].get("label").str(), Some(": i64"));
    assert_eq!(hints.items()[0].get("position"), &at(text, "const total", 0, 11));
    let folds = c.request("textDocument/foldingRange", obj([("textDocument", doc.clone())]));
    assert_eq!(folds.items().len(), 3);
    let tokens = c.request("textDocument/semanticTokens/full", obj([("textDocument", doc.clone())]));
    let data: Vec<i64> = tokens.get("data").items().iter().map(|n| n.int().unwrap()).collect();
    // The first token is `Shape` on line 0, column 7, 5 long: a struct, being declared.
    assert_eq!(&data[..5], [0, 7, 5, 4, 1]);
    assert_eq!(data.len() % 5, 0);
    assert!(data.len() / 5 >= 12, "{:?}", data);
    let found = c.request("workspace/symbol", obj([("query", "are".into())]));
    assert_eq!(found.items().iter().map(|s| s.get("name").str().unwrap()).collect::<Vec<_>>(), ["area"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `mut` name and a `for mut` element say on hover that they change a place in place.
#[test]
fn mutable_views_hover() {
    let dir = std::env::temp_dir().join(format!("uni-lsp-mut-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("views.uni");
    let text = "fn main() {\n    var lists: List<List<i64>> = [[1], [2]]\n    mut first = lists[0]\n    first.push(3)\n    for mut x in first {\n        x += 1\n    }\n    print(lists)\n}\n";
    std::fs::write(&file, text).unwrap();
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    assert!(c.diagnostics(&file).is_empty());
    let h = c.at("textDocument/hover", &doc, at(text, "first.push", 0, 1));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nmut first: List<i64>  // a mutable view: changes go to the place it names\n```"));
    let h = c.at("textDocument/hover", &doc, at(text, "x += 1", 0, 0));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nmut x: i64  // a mutable view: changes go to the place it names\n```"));
    let hints = c.request("textDocument/inlayHint", obj([("textDocument", doc.clone())]));
    assert_eq!(hints.items().len(), 1, "{:?}", hints);
    assert_eq!(hints.items()[0].get("label").str(), Some(": List<i64>"));
    assert_eq!(hints.items()[0].get("position"), &at(text, "mut first", 0, 9));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multiline_strings() {
    let dir = std::env::temp_dir().join(format!("uni-lsp-ml-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("text.uni");
    let text = "fn main() {\n    const name = \"ada\"\n    const text = \"\"\"\n        hello\n        {name}\n        \"\"\"\n    print(text)\n}\n";
    std::fs::write(&file, text).unwrap();
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    assert!(c.diagnostics(&file).is_empty());
    // The string folds like a block, up to its closing quotes.
    let folds = c.request("textDocument/foldingRange", obj([("textDocument", doc.clone())]));
    let ranges: Vec<(i64, i64)> = folds.items().iter().map(|f| (f.get("startLine").int().unwrap(), f.get("endLine").int().unwrap())).collect();
    assert!(ranges.contains(&(2, 4)), "{:?}", ranges);
    // A name interpolated on a later line of the string is highlighted where it is.
    let tokens = c.request("textDocument/semanticTokens/full", obj([("textDocument", doc.clone())]));
    let data: Vec<i64> = tokens.get("data").items().iter().map(|n| n.int().unwrap()).collect();
    let (mut line, mut col, mut found) = (0, 0, false);
    for t in data.chunks(5) {
        col = if t[0] == 0 { col + t[1] } else { t[1] };
        line += t[0];
        found |= (line, col, t[2]) == (4, 9, 4);
    }
    assert!(found, "{:?}", data);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_names_the_editors() {
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["lsp", "--help"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    for editor in ["VS Code", "Zed", "Neovim", "Helix", "Emacs", "Sublime"] {
        assert!(text.contains(editor), "{}", text);
    }
}

/// A scratch folder for one test, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("uni-lsp-{}-{}", tag, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SHAPES: &str = "interface Shape {
    fn area(self): f64
}

struct Circle implements Shape {
    radius: f64

    fn area(self): f64 {
        return 3.0 * self.radius * self.radius
    }
}

struct Square implements Shape {
    side: f64

    fn area(self): f64 {
        return self.side * self.side
    }
}

fn total<T: Shape>(shapes: [T]): f64 {
    var sum = 0.0
    for s in shapes {
        sum += s.area()
    }
    return sum
}

fn largest(circles: List<Circle>): Circle? {
    return circles.first()
}

fn main() {
    const c = Circle { radius: 2.0 }
    const big = largest([c.copy()])
    print(total([c]))
    print(total([Square { side: 1.0 }]))
    print(big)
}

test \"a circle has an area\" {
    assert Circle { radius: 1.0 }.area() > 2.0
}
";

/// The line and column a location starts at.
fn start_of(location: &Json) -> (i64, i64) {
    let s = location.get("range").get("start");
    (s.get("line").int().unwrap(), s.get("character").int().unwrap())
}

fn line_col(text: &str, needle: &str, nth: usize, skip: usize) -> (i64, i64) {
    let p = at(text, needle, nth, skip);
    (p.get("line").int().unwrap(), p.get("character").int().unwrap())
}

#[test]
fn type_definition_and_implementation() {
    let dir = Scratch::new("impl");
    let file = dir.file("shapes.uni", SHAPES);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    assert!(c.diagnostics(&file).is_empty());
    let text = SHAPES;
    // The type of a variable, and through an optional and a list.
    let d = c.at("textDocument/typeDefinition", &doc, at(text, "const c = ", 0, 6));
    assert_eq!(start_of(&d), line_col(text, "struct Circle", 0, 7));
    let d = c.at("textDocument/typeDefinition", &doc, at(text, "const big", 0, 6));
    assert_eq!(start_of(&d), line_col(text, "struct Circle", 0, 7));
    let d = c.at("textDocument/typeDefinition", &doc, at(text, "largest(circles", 0, 9));
    assert_eq!(start_of(&d), line_col(text, "struct Circle", 0, 7));
    // A function leads to what it returns.
    let d = c.at("textDocument/typeDefinition", &doc, at(text, "fn largest", 0, 4));
    assert_eq!(start_of(&d), line_col(text, "struct Circle", 0, 7));
    // From an interface to the types that implement it.
    let found = c.at("textDocument/implementation", &doc, at(text, "interface Shape", 0, 11));
    assert_eq!(found.items().iter().map(start_of).collect::<Vec<_>>(), [line_col(text, "struct Circle", 0, 7), line_col(text, "struct Square", 0, 7)]);
    // From an interface's method, and from a call through a type parameter, to the methods.
    let want = [line_col(text, "fn area(self): f64 {", 0, 3), line_col(text, "fn area(self): f64 {", 1, 3)];
    let found = c.at("textDocument/implementation", &doc, at(text, "fn area(self): f64\n", 0, 4));
    assert_eq!(found.items().iter().map(start_of).collect::<Vec<_>>(), want);
    let found = c.at("textDocument/implementation", &doc, at(text, "s.area()", 0, 3));
    assert_eq!(found.items().iter().map(start_of).collect::<Vec<_>>(), want);
    let h = c.at("textDocument/hover", &doc, at(text, "s.area()", 0, 3));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nfn Shape.area(self): f64\n```"));
    // And back: from a method or a type to what it implements.
    let found = c.at("textDocument/implementation", &doc, at(text, "fn area(self): f64 {", 1, 4));
    assert_eq!(found.items().iter().map(start_of).collect::<Vec<_>>(), [line_col(text, "fn area(self): f64\n", 0, 3)]);
    let found = c.at("textDocument/implementation", &doc, at(text, "struct Square", 0, 8));
    assert_eq!(found.items().iter().map(start_of).collect::<Vec<_>>(), [line_col(text, "interface Shape", 0, 10)]);
    // Renaming an interface's method renames the methods that implement it, and the calls.
    let e = c.request("textDocument/rename", obj([("textDocument", doc.clone()), ("position", at(text, "fn area(self): f64\n", 0, 4)), ("newName", "size".into())]));
    assert_eq!(edit_counts(&e), vec![("shapes.uni".to_string(), 5)]);
}

#[test]
fn highlights_and_call_hierarchy() {
    let mut c = Client::start();
    let store = root().join("examples/24_notes_service/notes/store.uni");
    let (doc, text) = c.open(&store);
    // Every use of a local in its file; the declaration is where it is written.
    let h = c.at("textDocument/documentHighlight", &doc, at(&text, "const rows = await self.db.query(\"select id, title, body, author from notes where id", 0, 6));
    let kinds: Vec<i64> = h.items().iter().map(|x| x.get("kind").int().unwrap()).collect();
    assert_eq!(kinds[0], 3);
    assert!(kinds.len() >= 3 && kinds[1..].iter().all(|k| *k == 2), "{:?}", h);
    // The functions that call a method, from another file.
    let items = c.at("textDocument/prepareCallHierarchy", &doc, at(&text, "fn create(", 0, 4));
    assert_eq!(items.items().len(), 1);
    let item = items.items()[0].clone();
    assert_eq!(item.get("name").str(), Some("Store.create"));
    assert_eq!(item.get("kind").int(), Some(6));
    let calls = c.request("callHierarchy/incomingCalls", obj([("item", item)]));
    assert_eq!(calls.items().len(), 1, "{:?}", calls);
    let from = calls.items()[0].get("from");
    assert_eq!(from.get("name").str(), Some("create"));
    assert!(from.get("uri").str().unwrap().ends_with("/web/api.uni"));
    assert_eq!(calls.items()[0].get("fromRanges").items().len(), 1);
    // The functions a method calls.
    let items = c.at("textDocument/prepareCallHierarchy", &doc, at(&text, "fn get(", 0, 4));
    let calls = c.request("callHierarchy/outgoingCalls", obj([("item", items.items()[0].clone())]));
    let names: Vec<&str> = calls.items().iter().map(|x| x.get("to").get("name").str().unwrap()).collect();
    assert!(names.contains(&"Store.tags_of") && names.contains(&"note_of") && names.contains(&"Database.query"), "{:?}", names);
    // Not a function: nothing to show.
    assert!(c.at("textDocument/prepareCallHierarchy", &doc, at(&text, "    db: sqlite", 0, 5)).is_null());
}

#[test]
fn selection_ranges_lenses_and_tokens() {
    let dir = Scratch::new("sel");
    let file = dir.file("shapes.uni", SHAPES);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    let text = SHAPES;
    // Growing a selection from a name: the name, the statement, the block's inside, the
    // block, the loop it belongs to, and on up to the whole file, each inside the next.
    let r = c.request("textDocument/selectionRange", obj([("textDocument", doc.clone()), ("positions", vec![at(text, "sum += s.area()", 0, 8)].into())]));
    let mut ranges = vec![];
    let mut node = r.items()[0].clone();
    loop {
        let range = node.get("range");
        let s = range.get("start");
        let e = range.get("end");
        ranges.push(((s.get("line").int().unwrap(), s.get("character").int().unwrap()), (e.get("line").int().unwrap(), e.get("character").int().unwrap())));
        if node.get("parent").is_null() {
            break;
        }
        node = node.get("parent").clone();
    }
    assert_eq!(ranges[0], (line_col(text, "s.area()", 0, 0), line_col(text, "s.area()", 0, 1)));
    assert!(ranges.contains(&(line_col(text, "sum += s.area()", 0, 0), line_col(text, "sum += s.area()", 0, 15))), "{:?}", ranges);
    assert!(ranges.contains(&(line_col(text, "for s in", 0, 0), line_col(text, "    }\n    return sum", 0, 5))), "{:?}", ranges);
    assert_eq!(*ranges.last().unwrap(), ((0, 0), (text.lines().count() as i64, 0)));
    for w in ranges.windows(2) {
        assert!(w[1].0 <= w[0].0 && w[0].1 <= w[1].1 && w[0] != w[1], "{:?}", ranges);
    }
    // Run and Debug above `main`, and above each test with its name.
    let lenses = c.request("textDocument/codeLens", obj([("textDocument", doc.clone())]));
    let got: Vec<(String, String, i64)> = lenses.items().iter().map(|l| (l.get("command").get("title").str().unwrap().to_string(), l.get("command").get("command").str().unwrap().to_string(), start_of(l).0)).collect();
    let main_line = line_col(text, "fn main", 0, 0).0;
    let test_line = line_col(text, "test \"a circle", 0, 0).0;
    assert_eq!(
        got,
        [
            ("Run".to_string(), "uni.run".to_string(), main_line),
            ("Debug".to_string(), "uni.debug".to_string(), main_line),
            ("Run test".to_string(), "uni.runTest".to_string(), test_line),
            ("Debug test".to_string(), "uni.debugTest".to_string(), test_line)
        ]
    );
    assert_eq!(lenses.items()[2].get("command").get("arguments").items()[1].str(), Some("a circle has an area"));
    // Tokens for part of the file are the full file's tokens on those lines.
    let full = c.request("textDocument/semanticTokens/full", obj([("textDocument", doc.clone())]));
    let decode = |data: &Json| -> Vec<(i64, i64, i64, i64)> {
        let (mut line, mut col) = (0, 0);
        data.items()
            .chunks(5)
            .map(|t| {
                let t: Vec<i64> = t.iter().map(|n| n.int().unwrap()).collect();
                col = if t[0] == 0 { col + t[1] } else { t[1] };
                line += t[0];
                (line, col, t[2], t[3])
            })
            .collect()
    };
    let all = decode(full.get("data"));
    let (lo, hi) = (line_col(text, "fn total", 0, 0).0, line_col(text, "fn largest", 0, 0).0);
    let range = obj([("start", obj([("line", lo.into()), ("character", 0i64.into())])), ("end", obj([("line", hi.into()), ("character", 0i64.into())]))]);
    let part = c.request("textDocument/semanticTokens/range", obj([("textDocument", doc.clone()), ("range", range)]));
    let want: Vec<_> = all.iter().filter(|t| t.0 >= lo && t.0 < hi).cloned().collect();
    assert!(!want.is_empty());
    assert_eq!(decode(part.get("data")), want);
    // After an edit, only what changed is sent, and it gives the new tokens.
    let edited = text.replacen("    var sum = 0.0\n", "    var sum = 0.0\n    const extra = sum\n", 1);
    c.change(&doc, &edited);
    let id = full.get("resultId").str().unwrap().to_string();
    let delta = c.request("textDocument/semanticTokens/full/delta", obj([("textDocument", doc.clone()), ("previousResultId", id.as_str().into())]));
    let mut data: Vec<Json> = full.get("data").items().to_vec();
    for e in delta.get("edits").items() {
        let start = e.get("start").int().unwrap() as usize;
        let count = e.get("deleteCount").int().unwrap() as usize;
        data.splice(start..start + count, e.get("data").items().iter().cloned());
    }
    let fresh = c.request("textDocument/semanticTokens/full", obj([("textDocument", doc.clone())]));
    assert_eq!(Json::Arr(data), fresh.get("data").clone());
    assert!(delta.get("edits").items()[0].get("data").items().len() < fresh.get("data").items().len() / 2);
}

#[test]
fn range_formatting() {
    let dir = Scratch::new("rfmt");
    let text = "fn main() {\n    const a=1+2\n    const b=a*2\n    print(a+b)\n}\n";
    let file = dir.file("messy.uni", text);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    let range = |l1: i64, c1: i64, l2: i64, c2: i64| obj([("start", obj([("line", l1.into()), ("character", c1.into())])), ("end", obj([("line", l2.into()), ("character", c2.into())]))]);
    // Only the line asked for is laid out; the others are left as they are.
    let edits = c.request("textDocument/rangeFormatting", obj([("textDocument", doc.clone()), ("range", range(2, 6, 2, 8)), ("options", obj([]))]));
    assert_eq!(edits.items().len(), 1, "{:?}", edits);
    let e = &edits.items()[0];
    assert_eq!(e.get("newText").str(), Some("    const b = a * 2"));
    assert_eq!(start_of(e), (2, 0));
    assert_eq!(e.get("range").get("end"), &obj([("line", 2i64.into()), ("character", 15i64.into())]));
    // A line already laid out needs nothing.
    let edits = c.request("textDocument/rangeFormatting", obj([("textDocument", doc.clone()), ("range", range(0, 0, 0, 3)), ("options", obj([]))]));
    assert!(edits.items().is_empty(), "{:?}", edits);
}

/// Every fix `uni check` offers for an error is a quick fix in the editor.
#[test]
fn every_fix_is_a_quick_fix() {
    let mut files: Vec<PathBuf> = vec![];
    for d in ["examples/errors", "compiler/tests/errors", "compiler/tests/warnings"] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(root().join(d)).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().map(|e| e == "uni").unwrap_or(false)).collect();
        found.sort();
        files.extend(found);
    }
    let mut c = Client::start();
    let whole = obj([("start", obj([("line", 0i64.into()), ("character", 0i64.into())])), ("end", obj([("line", 9999i64.into()), ("character", 0i64.into())]))]);
    let mut checked = 0;
    for file in files {
        let out = Command::new(env!("CARGO_BIN_EXE_uni")).current_dir(root()).args(["check", "--json"]).arg(&file).output().unwrap();
        let mut want: Vec<String> = vec![];
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let d = json::parse(line).unwrap();
            if !d.get("file").str().map(|f| root().join(f) == file).unwrap_or(false) {
                continue;
            }
            for f in d.get("fixes").items() {
                let t = f.get("description").str().unwrap();
                want.push(format!("{}{}", t[..1].to_uppercase(), &t[1..]));
            }
        }
        want.sort();
        want.dedup();
        let (doc, _) = c.open(&file);
        let actions = c.request("textDocument/codeAction", obj([("textDocument", doc.clone()), ("range", whole.clone()), ("context", obj([("diagnostics", Json::Arr(vec![]))]))]));
        let mut got: Vec<String> = actions.items().iter().map(|a| a.get("title").str().unwrap().to_string()).collect();
        got.sort();
        got.dedup();
        assert_eq!(got, want, "{}", file.display());
        checked += want.len();
        c.notify("textDocument/didClose", obj([("textDocument", doc)]));
    }
    assert!(checked > 20, "only {} fixes were compared", checked);
}

#[test]
fn refactoring_fixes() {
    let dir = Scratch::new("refactor");
    let text = "interface Shape {\n    fn area(self): f64\n    fn name(self): str\n}\n\nstruct Circle implements Shape {\n    radius: f64\n}\n\nenum Light {\n    Red\n    Amber\n    Green\n}\n\nfn act(l: Light): str {\n    return match l {\n        Red => \"stop\"\n    }\n}\n\nfn main() {\n    print(act(Light.Red))\n    print(sqrt(2.0))\n}\n";
    let file = dir.file("refactor.uni", text);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    let whole = obj([("start", obj([("line", 0i64.into()), ("character", 0i64.into())])), ("end", obj([("line", 99i64.into()), ("character", 0i64.into())]))]);
    let ask = |c: &mut Client, only: Option<&str>| {
        let mut context = vec![("diagnostics".to_string(), Json::Arr(vec![]))];
        if let Some(k) = only {
            context.push(("only".to_string(), vec![Json::from(k)].into()));
        }
        c.request("textDocument/codeAction", obj([("textDocument", doc.clone()), ("range", whole.clone()), ("context", Json::Obj(context))]))
    };
    let actions = ask(&mut c, None);
    let by_title = |t: &str| actions.items().iter().find(|a| a.get("title").str() == Some(t)).unwrap_or_else(|| panic!("no `{}` in {:?}", t, actions)).clone();
    // The two missing methods, in one action though each is its own error.
    let add = by_title("Add the methods `area`, `name` that `Shape` requires");
    assert_eq!(actions.items().iter().filter(|a| a.get("title") == add.get("title")).count(), 1);
    let Json::Obj(changes) = add.get("edit").get("changes") else { panic!() };
    let inserted = changes[0].1.items()[0].get("newText").str().unwrap();
    assert_eq!(inserted, "\n    fn area(self): f64 {\n        panic(\"not written yet\")\n    }\n\n    fn name(self): str {\n        panic(\"not written yet\")\n    }\n");
    // Every case a `match` misses.
    let arms = by_title("Add arms for the 2 missing cases");
    let Json::Obj(changes) = arms.get("edit").get("changes") else { panic!() };
    assert_eq!(changes[0].1.items()[0].get("newText").str(), Some("        Amber => panic(\"not handled yet\")\n        Green => panic(\"not handled yet\")\n"));
    // A name the standard library has: written with its module, which is imported.
    let import = by_title("Import `math` and write `math.sqrt`");
    assert_eq!(edit_counts(import.get("edit")), vec![("refactor.uni".to_string(), 2)]);
    // Only safe fixes go into `source.fixAll`, and there are none here.
    assert!(ask(&mut c, Some("source.fixAll")).items().is_empty());
    c.change(&doc, &text.replace("radius: f64", "Radius: f64").replace("    print(sqrt(2.0))\n", ""));
    let all = ask(&mut c, Some("source.fixAll"));
    assert_eq!(all.items().len(), 1, "{:?}", all);
    assert_eq!(all.items()[0].get("kind").str(), Some("source.fixAll"));
}

/// Completion right after the dot of a call already written out: `module.|function(x)`.
#[test]
fn completion_before_a_written_call() {
    let mut c = Client::start();
    let api = root().join("examples/24_notes_service/web/api.uni");
    let (doc, text) = c.open(&api);
    for (needle, want) in [("note.parse_draft(", "parse_draft"), ("http.json(", "json")] {
        let items = labels(&c.at("textDocument/completion", &doc, at(&text, needle, 0, needle.find('.').unwrap() + 1)));
        assert!(items.contains(&want.to_string()), "{}: {:?}", needle, items);
    }
    let dir = Scratch::new("calls");
    let file = dir.file("calls.uni", "import math\nimport fs\n\nfn main() {\n    print(math.sqrt(2.0))\n    print(fs.exists(\"x\"))\n}\n");
    let (doc, text) = c.open(&file);
    for (needle, want) in [("math.sqrt", "sqrt"), ("fs.exists", "exists")] {
        let items = labels(&c.at("textDocument/completion", &doc, at(&text, needle, 0, needle.find('.').unwrap() + 1)));
        assert!(items.contains(&want.to_string()), "{}: {:?}", needle, items);
    }
}

/// A request the editor has cancelled is answered as cancelled, without being worked on.
#[test]
fn cancelled_requests() {
    let mut c = Client::start();
    let api = root().join("examples/24_notes_service/web/api.uni");
    let (doc, text) = c.open(&api);
    let id = c.next + 1;
    c.notify("$/cancelRequest", obj([("id", id.into())]));
    c.next += 1;
    c.send(obj([("jsonrpc", "2.0".into()), ("id", id.into()), ("method", "textDocument/hover".into()), ("params", obj([("textDocument", doc.clone()), ("position", at(&text, "fn error_json", 0, 5))]))]));
    let answer = loop {
        let m = c.read();
        if m.get("id").int() == Some(id) {
            break m;
        }
    };
    assert_eq!(answer.get("error").get("code").int(), Some(-32800));
    // The next one is answered.
    let h = c.at("textDocument/hover", &doc, at(&text, "fn error_json", 0, 5));
    assert!(h.get("contents").get("value").str().unwrap().contains("fn error_json"));
}

/// The server keeps the files that did not change from one check to the next. A change that
/// moves the files after it, or not, leaves every answer about them right.
#[test]
fn edits_keep_other_files_right() {
    let mut c = Client::start();
    let store = root().join("examples/24_notes_service/notes/store.uni");
    let api = root().join("examples/24_notes_service/web/api.uni");
    let note = root().join("examples/24_notes_service/notes/note.uni");
    let (sdoc, stext) = c.open(&store);
    let (adoc, atext) = c.open(&api);
    let note_text = std::fs::read_to_string(&note).unwrap();
    let want = c.at("textDocument/definition", &adoc, at(&atext, "app.store.create", 0, 11));
    let parse_draft = c.at("textDocument/definition", &adoc, at(&atext, "note.parse_draft(", 0, 6));
    assert_eq!(start_of(&parse_draft), line_col(&note_text, "fn parse_draft", 0, 3));
    for grow in [10usize, 20_000, 3, 0] {
        let t = stext.replacen("// Copies of a store", &format!("//{}\n// Copies of a store", "x".repeat(grow)), 1);
        c.change(&sdoc, &t);
        assert!(c.diagnostics(&store).is_empty() && c.diagnostics(&api).is_empty());
        let d = c.at("textDocument/definition", &adoc, at(&atext, "app.store.create", 0, 11));
        assert_eq!(d.get("uri"), want.get("uri"));
        assert_eq!(start_of(&d).0, start_of(&want).0 + 1);
        let d = c.at("textDocument/definition", &adoc, at(&atext, "note.parse_draft(", 0, 6));
        assert_eq!(start_of(&d), start_of(&parse_draft), "after adding {} characters", grow);
        let h = c.at("textDocument/hover", &adoc, at(&atext, "fn error_json", 0, 5));
        assert!(h.get("contents").get("value").str().unwrap().starts_with("```uni\nfn error_json("), "{:?}", h);
    }
}

/// A deprecated item is struck through where it is offered and where it is used, and its
/// replacement is a quick fix.
#[test]
fn deprecated_items_are_struck_through() {
    let mut c = Client::start();
    let dir = Scratch::new("deprecated");
    dir.file("shapes.uni", "@deprecated(\"use `area`\", replace: \"area\")\npub fn size(side: f64): f64 {\n    return side * side\n}\n\npub fn area(side: f64): f64 {\n    return side * side\n}\n");
    let main = dir.file("main.uni", "import shapes\n\nfn main() {\n    print(shapes.size(2.0))\n}\n");
    let (doc, text) = c.open(&main);
    let d = c.diagnostics(&main);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("W0002"));
    assert_eq!(d[0].get("tags"), &Json::Arr(vec![2i64.into()]));
    let items = c.at("textDocument/completion", &doc, at(&text, "shapes.size", 0, 7));
    let size = items.items().iter().find(|i| i.get("label").str() == Some("size")).expect("`size` is offered");
    assert_eq!(size.get("tags"), &Json::Arr(vec![1i64.into()]));
    let area = items.items().iter().find(|i| i.get("label").str() == Some("area")).expect("`area` is offered");
    assert!(area.get("tags").is_null(), "{:?}", area);
    let h = c.at("textDocument/hover", &doc, at(&text, "shapes.size", 0, 8));
    assert!(h.get("contents").get("value").str().unwrap().contains("@deprecated(\"use `area`\", replace: \"area\")\nfn size("), "{:?}", h);
    let range = d[0].get("range").clone();
    let actions = c.request("textDocument/codeAction", obj([("textDocument", doc.clone()), ("range", range), ("context", obj([("diagnostics", Json::Arr(d.clone()))]))]));
    assert!(actions.items().iter().any(|a| a.get("title").str() == Some("Use `area` instead")), "{:?}", actions);
}

/// Children blocks, implicit members and field calls (SPEC.md sections 8.2, 9.1 and 9.2): hover,
/// definition and completion work on them, also while a block is half typed.
#[test]
fn children_blocks_and_implicit_members() {
    let mut c = Client::start();
    let file = root().join("compiler/tests/programs/implicit_members.uni");
    let (doc, text) = c.open(&file);
    // A bare variant goes to its declaration, and shows it.
    let d = c.at("textDocument/definition", &doc, at(&text, "align: Center))", 0, 7));
    assert_eq!(d.get("range").get("start"), &at(&text, "Center, End }", 0, 0));
    let h = c.at("textDocument/hover", &doc, at(&text, "align: Center))", 0, 7));
    assert!(h.get("contents").get("value").str().unwrap_or("").contains("Center"), "{:?}", h);
    // A variant inside a children block.
    let d = c.at("textDocument/definition", &doc, at(&text, "        Fast\n        if big", 0, 9));
    assert_eq!(d.get("range").get("start"), &at(&text, "Fast }", 0, 0));
    let file = root().join("compiler/tests/conformance/09_constructors.uni");
    let (doc, text) = c.open(&file);
    // A bare constructor, and one in a chain.
    let d = c.at("textDocument/definition", &doc, at(&text, "wait(Seconds(2))", 0, 6));
    assert_eq!(d.get("range").get("start"), &at(&text, "fn Seconds(", 0, 3));
    let h = c.at("textDocument/hover", &doc, at(&text, "plus(Millis(500))", 0, 6));
    assert!(h.get("contents").get("value").str().unwrap_or("").contains("fn Duration.Millis(n: i64): Duration"), "{:?}", h);
    // A field called as a method.
    let file = root().join("compiler/tests/programs/field_calls.uni");
    let (doc, text) = c.open(&file);
    let d = c.at("textDocument/definition", &doc, at(&text, "l.on_event(\"a\")", 0, 3));
    assert_eq!(d.get("range").get("start"), &at(&text, "on_event: fn(str)", 0, 0));
    // In a children block, half typed: completion offers the names in scope, and a dot the
    // members of what is before it.
    let file = root().join("compiler/tests/programs/children_blocks.uni");
    let (doc, text) = c.open(&file);
    let t = text.replacen("        file(\"first\")\n", "        file(\"first\")\n        fi\n        extra.\n", 1);
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "        fi\n", 0, 10)));
    assert!(items.contains(&"file".to_string()), "{:?}", items);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "        extra.\n", 0, 14)));
    assert!(items.contains(&"name".to_string()) && items.contains(&"show".to_string()), "{:?}", items);
    let h = c.at("textDocument/hover", &doc, at(&t, "folder(\"closed\"", 0, 2));
    assert!(h.get("contents").get("value").str().unwrap_or("").contains("fn folder("), "{:?}", h);
    assert!(!c.diagnostics(&file).is_empty());
}

/// The built-in functions, types and methods are documented: hover shows what they do, and go
/// to definition opens their documented declarations.
#[test]
fn builtins_are_documented() {
    let mut c = Client::start();
    let file = root().join("examples/17_c_interop.uni");
    let (doc, text) = c.open(&file);
    let hover = |c: &mut Client, needle: &str, skip: usize| c.at("textDocument/hover", &doc, at(&text, needle, 0, skip)).get("contents").get("value").str().unwrap_or("").to_string();
    let h = hover(&mut c, "print(c.abs", 1);
    assert!(h.starts_with("```uni\nfn print(value)\n```\n\nWrites a value"), "{}", h);
    for (needle, skip, shown) in [("String.new()", 8, "fn String.new(): String"), ("text.bytes()", 6, "fn str.bytes(): iterator of u8"), ("push_char(", 2, "fn String.push_char(c: char)"), ("copy.ptr", 6, "CString.ptr: *u8"), ("(ch: i32)", 6, "type i32")] {
        let h = hover(&mut c, needle, skip);
        assert!(h.starts_with(&format!("```uni\n{}\n```\n\n", shown)), "{}: {}", needle, h);
    }
    let d = c.at("textDocument/definition", &doc, at(&text, "print(c.abs", 0, 1));
    let builtin = d.get("uri").str().unwrap().strip_prefix("file://").unwrap().to_string();
    assert!(builtin.ends_with("/builtin.uni") && std::fs::read_to_string(&builtin).unwrap().contains("fn print(value)"), "{:?}", d);
    // A type's static functions after its name, and the documentation of a signature.
    let t = text.replacen("    var result = String.new()\n", "    var result = String.new()\n    String.\n", 1);
    c.change(&doc, &t);
    let items = labels(&c.at("textDocument/completion", &doc, at(&t, "    String.\n", 0, 11)));
    assert_eq!(items, ["new", "from_utf8", "from_utf8_lossy"]);
    let s = c.at("textDocument/signatureHelp", &doc, at(&t, "push_char(", 0, 10));
    let sig = &s.get("signatures").items()[0];
    assert_eq!(sig.get("label").str(), Some("fn String.push_char(c: char)"));
    assert!(sig.get("documentation").get("value").str().unwrap_or("").contains("UTF-8"), "{:?}", sig);
}

/// What the imported C headers declare: hover shows it as Uni sees it and as the header writes
/// it, go to definition opens the header, and `c.` offers all of it.
#[test]
fn c_headers() {
    let dir = std::env::temp_dir().join(format!("uni-lsp-c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let header = "#include <stddef.h>\n\n/* Adds two numbers,\n * as C does. */\nint my_add(int left, int right);\n#define MY_LIMIT 42\n";
    std::fs::write(dir.join("mylib.h"), header).unwrap();
    let main = dir.join("main.uni");
    std::fs::write(&main, "import c \"mylib.h\"\nimport c \"string.h\"\n\nfn main() {\n    unsafe {\n        print(c.my_add(1, c.MY_LIMIT))\n        print(c.strlen(c\"hi\"))\n    }\n}\n").unwrap();
    let mut c = Client::start();
    let (doc, text) = c.open(&main);
    let h = c.at("textDocument/hover", &doc, at(&text, "my_add(1", 0, 1));
    assert_eq!(h.get("contents").get("value").str(), Some("```uni\nfn c.my_add(left: i32, right: i32): i32\n```\n\n```c\nint my_add(int left, int right);\n```\n\nAdds two numbers,\nas C does.\n\n*Declared in `mylib.h`*"));
    let h = c.at("textDocument/hover", &doc, at(&text, "MY_LIMIT", 0, 1));
    assert!(h.get("contents").get("value").str().unwrap_or("").starts_with("```uni\nconst c.MY_LIMIT: i32\n```\n\n```c\n#define MY_LIMIT 42\n```"), "{:?}", h);
    let d = c.at("textDocument/definition", &doc, at(&text, "my_add(1", 0, 1));
    assert!(d.get("uri").str().unwrap().ends_with("/mylib.h"), "{:?}", d);
    assert_eq!(d.get("range").get("start"), &at(header, "my_add(int", 0, 0));
    let d = c.at("textDocument/definition", &doc, at(&text, "strlen", 0, 1));
    assert!(d.get("uri").str().unwrap().ends_with("string.h"), "{:?}", d);
    // What the headers declare cannot be renamed.
    assert!(c.at("textDocument/prepareRename", &doc, at(&text, "my_add(1", 0, 1)).is_null());
    // Everything the headers declare after `c.`, though the program does not use it yet, and
    // its signature while the arguments are typed.
    let t = text.replacen("        print(c.strlen(c\"hi\"))\n", "        print(c.strlen(c\"hi\"))\n        c.\n", 1);
    c.change(&doc, &t);
    let items = c.at("textDocument/completion", &doc, at(&t, "        c.\n", 0, 10));
    let names = labels(&items);
    for n in ["my_add", "MY_LIMIT", "strlen", "memcpy"] {
        assert!(names.contains(&n.to_string()), "{} is not offered: {:?}", n, names.len());
    }
    assert!(!names.iter().any(|n| n.starts_with("__")), "reserved names are offered");
    let add = items.items().iter().find(|i| i.get("label").str() == Some("my_add")).unwrap();
    assert_eq!(add.get("insertText").str(), Some("my_add(${1:left}, ${2:right})"));
    assert_eq!(add.get("detail").str(), Some("int my_add(int left, int right)"));
    let t = text.replacen("        print(c.strlen(c\"hi\"))\n", "        print(c.strlen(c\"hi\"))\n        c.my_add(1, \n", 1);
    c.change(&doc, &t);
    let s = c.at("textDocument/signatureHelp", &doc, at(&t, "c.my_add(1, \n", 0, 12));
    assert_eq!(s.get("signatures").items()[0].get("label").str(), Some("fn c.my_add(left: i32, right: i32): i32"));
    assert_eq!(s.get("activeParameter").int(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Asset paths: completed a folder at a time (images only for `ui.asset`), described on hover,
/// opened by go to definition, and checked as the file is edited. §12.3/assets-editors
#[test]
fn asset_paths() {
    let dir = Scratch::new("assets");
    std::fs::create_dir_all(dir.0.join("assets/images/icons")).unwrap();
    let png = |w: u8, h: u8| [b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".as_slice(), &[0, 0, 0, w, 0, 0, 0, h], &[8, 6, 0, 0, 0]].concat();
    std::fs::write(dir.0.join("assets/images/logo.png"), png(2, 3)).unwrap();
    std::fs::write(dir.0.join("assets/images/icons/x.png"), png(1, 1)).unwrap();
    // A JPEG's start: SOI, a JFIF segment, and a frame header of 37 rows of 45.
    std::fs::write(dir.0.join("assets/images/photo.jpg"), b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x11\x08\0\x25\0\x2d\x03").unwrap();
    std::fs::write(dir.0.join("assets/images/notes.md"), "notes").unwrap();
    std::fs::write(dir.0.join("assets/words.txt"), "hello").unwrap();
    dir.file("uni.toml", "[package]\nname = \"pics\"\n");
    let text = "@experimental import ui\n@experimental import assets\n\nfn main(): Result<void> {\n    const logo = ui.asset(\"images/logo.png\")\n    print(logo.width)\n    print(assets.text(\"words.txt\")?)\n}\n";
    let file = dir.file("main.uni", text);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    assert!(c.diagnostics(&file).is_empty(), "{:?}", c.diagnostics(&file));
    // `ui.asset("|`: folders, and no file that is not an image.
    let items = c.at("textDocument/completion", &doc, at(text, "ui.asset(\"", 0, 10));
    assert_eq!(labels(&items), ["images/"]);
    assert_eq!(items.items()[0].get("textEdit").get("newText").str(), Some("images/"));
    // `ui.asset("images/|`.
    let items = c.at("textDocument/completion", &doc, at(text, "images/logo", 0, 7));
    assert_eq!(labels(&items), ["icons/", "logo.png", "photo.jpg"]);
    let logo = &items.items()[1];
    assert_eq!(logo.get("textEdit").get("newText").str(), Some("images/logo.png"));
    assert_eq!(logo.get("detail").str(), Some("PNG image, 2 × 3 pixels, 29 bytes"));
    assert_eq!(items.items()[2].get("detail").str(), Some("JPEG image, 45 × 37 pixels, 18 bytes"));
    // `assets.text("|`: every file.
    let items = labels(&c.at("textDocument/completion", &doc, at(text, "words.txt", 0, 0)));
    assert_eq!(items, ["images/", "words.txt"]);
    let hover = c.at("textDocument/hover", &doc, at(text, "logo.png", 0, 2));
    assert!(hover.get("contents").get("value").str().unwrap().contains("**assets/images/logo.png**\n\nPNG image, 2 × 3 pixels"), "{:?}", hover);
    let def = c.at("textDocument/definition", &doc, at(text, "words.txt", 0, 2));
    assert!(def.get("uri").str().unwrap().ends_with("/assets/words.txt"), "{:?}", def);
    // A path written wrong is an error as it is typed, with the file meant.
    let wrong = text.replace("images/logo.png", "images/logo.pgn");
    c.change(&doc, &wrong);
    let diags = c.diagnostics(&file);
    assert_eq!(diags.len(), 1, "{:?}", diags);
    assert_eq!(diags[0].get("code").str(), Some("E0510"));
    assert!(diags[0].get("message").str().unwrap().contains("no asset `assets/images/logo.pgn`"), "{:?}", diags);
}

/// Errors keep coming after an edit to a program that imports `ui`, whose trees the compiler
/// writes methods into: those trees are parsed again rather than reused with stale positions.
#[test]
fn errors_after_an_edit_in_a_ui_program() {
    let dir = Scratch::new("ui-edit");
    let text = "@experimental import ui\n\nfn main() {\n    const p = ui.picture_png([])\n    print(1)\n}\n";
    let file = dir.file("main.uni", text);
    let mut c = Client::start();
    let (doc, _) = c.open(&file);
    assert!(c.diagnostics(&file).is_empty());
    c.change(&doc, &text.replace("print(1)", "print(nope)"));
    let d = c.diagnostics(&file);
    assert_eq!(d.len(), 1, "{:?}", d);
    assert_eq!(d[0].get("code").str(), Some("E0110"));
}
