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
