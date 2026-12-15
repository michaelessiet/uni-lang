//! Live reload: `uni dev` and `uni run --watch` are started on scratch programs, the files
//! are edited the way a person would, and what the programs do next is checked.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

struct Session {
    child: Child,
    out: Receiver<String>,
    err: Receiver<String>,
    dir: PathBuf,
    seen_out: Vec<String>,
    seen_err: Vec<String>,
}

fn lines(r: impl Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for l in BufReader::new(r).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    rx
}

impl Session {
    fn start(name: &str, args: &[&str], files: &[(&str, &str)]) -> Session {
        Self::start_with(name, args, files, &[])
    }

    fn start_with(name: &str, args: &[&str], files: &[(&str, &str)], env: &[(&str, &str)]) -> Session {
        let dir = std::env::temp_dir().join(format!("uni-reload-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, text) in files {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), text).unwrap();
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_uni")).args(args).envs(env.iter().copied()).current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let out = lines(child.stdout.take().unwrap());
        let err = lines(child.stderr.take().unwrap());
        Session { child, out, err, dir, seen_out: vec![], seen_err: vec![] }
    }

    fn wait(rx: &Receiver<String>, seen: &mut Vec<String>, what: &str, test: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let left = deadline.checked_duration_since(Instant::now()).unwrap_or_else(|| panic!("never saw {}; saw:\n{}", what, seen.join("\n")));
            if let Ok(l) = rx.recv_timeout(left) {
                seen.push(l.clone());
                if test(&l) {
                    return l;
                }
            }
        }
    }

    /// The next line the program prints that passes `test`.
    fn out(&mut self, what: &str, test: impl Fn(&str) -> bool) -> String {
        Self::wait(&self.out, &mut self.seen_out, what, test)
    }

    /// The next line `uni` itself says that passes `test`.
    fn err(&mut self, what: &str, test: impl Fn(&str) -> bool) -> String {
        Self::wait(&self.err, &mut self.seen_err, what, test)
    }

    fn edit(&self, path: &str, from: &str, to: &str) {
        self.edits(path, &[(from, to)]);
    }

    /// Several changes saved at once. Saved one by one, `uni dev` may take them as separate
    /// changes when the machine is slow, and say more than the test waits for.
    fn edits(&self, path: &str, changes: &[(&str, &str)]) {
        let p = self.dir.join(path);
        let mut text = std::fs::read_to_string(&p).unwrap();
        for (from, to) in changes {
            assert!(text.contains(from), "`{}` is not in {}", from, path);
            text = text.replacen(from, to, 1);
        }
        // Long enough after the last write for the file's time to differ.
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(&p, text).unwrap();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The program is a child of `uni`; it ends when its connection closes.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const COUNTER: &str = "import dev
import time

struct State {
    count: i64 = 0
}

fn label(n: i64): String {
    return \"count {n}\"
}

fn main() {
    var state = dev.keep(State {})
    while state.count < 100000 {
        state.count += 1
        print(label(state.count))
        time.sleep_blocking(20)
        dev.checkpoint(mut state)
    }
}
";

fn number(line: &str) -> i64 {
    line.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}

#[test]
fn a_loop_keeps_its_state() {
    let mut s = Session::start("counter", &["dev", "counter.uni"], &[("counter.uni", COUNTER)]);
    s.out("the first line", |l| l == "count 1");
    // A function's body: swapped in, and the count carries on.
    s.edit("counter.uni", "return \"count {n}\"", "return \"COUNT {n}\"");
    let said = s.err("the reload", |l| l.contains("reloaded"));
    assert!(said.contains("reloaded counter.uni") && said.contains("(state kept)"), "{}", said);
    let n = number(&s.out("the new label", |l| l.starts_with("COUNT ")));
    assert!(n > 1, "the count started again: {}", n);
    // A field with a default: `main` starts again in the new code with its state, and the
    // new field has its default.
    s.edits("counter.uni", &[("    count: i64 = 0\n", "    count: i64 = 0\n    step: i64 = 1000\n"), ("state.count += 1", "state.count += state.step")]);
    let said = s.err("the restart of main", |l| l.contains("restarted `main`") && l.contains("gained the field `step`"));
    assert!(said.contains("state kept") && said.contains("State.step is new"), "{}", said);
    let m = number(&s.out("a count above a thousand", |l| l.starts_with("COUNT ") && number(l) > 1000));
    assert!(m > n, "the count did not carry on: {} then {}", n, m);
    // A syntax error: the errors are shown and the old code keeps running.
    s.edit("counter.uni", "return \"COUNT {n}\"", "return \"COUNT {n}\" +");
    s.err("the error", |l| l.contains("error[E0001]"));
    s.err("the note", |l| l.contains("keeps running the last good code"));
    s.out("more output from the old code", |l| l.starts_with("COUNT "));
    // Fixed: the reload happens.
    s.edit("counter.uni", "return \"COUNT {n}\" +", "return \"n={n}\"");
    s.err("the reload", |l| l.contains("reloaded counter.uni"));
    let k = number(&s.out("the newest label", |l| l.starts_with("n=")));
    assert!(k > m, "{} then {}", m, k);
    // A field's type changes: that field starts again, the rest is kept, and the reason is given.
    s.edits("counter.uni", &[("    step: i64 = 1000\n", "    step: String = \"ab\"\n"), ("state.count += state.step", "state.count += state.step.len")]);
    let said = s.err("the reason", |l| l.contains("the type of `State.step` changed from `i64` to `String`"));
    assert!(said.contains("State.step starts again"), "{}", said);
    let j = number(&s.out("the count going on by two", |l| l.starts_with("n=") && number(l) > k && (number(l) - k) % 1000 != 0));
    assert!(j > k, "{} then {}", k, j);
}

const MADE_BEFORE: &str = "import dev
import time

interface Shape {
    fn name(self): String
}

struct Dot implements Shape {
    size: i64 = 1

    fn name(self): String {
        return \"dot v1\"
    }
}

fn main() {
    const base = 10
    const add: fn(i64): i64 = (n) => n + base
    const shape: Box<any Shape> = Box.new(Dot {})
    var i = 0
    while i < 100000 {
        i += 1
        print(\"{shape.name()} add={add(1)}\")
        time.sleep_blocking(20)
        dev.checkpoint()
    }
}
";

/// A closure and an `any` value made before a reload run the code loaded since.
#[test]
fn values_made_before_a_reload_run_new_code() {
    let mut s = Session::start("made", &["dev", "made.uni"], &[("made.uni", MADE_BEFORE)]);
    s.out("the first line", |l| l == "dot v1 add=11");
    s.edit("made.uni", "return \"dot v1\"", "return \"dot v2\"");
    s.err("the reload", |l| l.contains("reloaded made.uni"));
    s.out("the new method", |l| l == "dot v2 add=11");
    // The closure's body: it lives in `main`, which is not started again for it.
    s.edit("made.uni", "(n) => n + base", "(n) => n * 2 + base");
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("restarted"));
    assert!(said.contains("reloaded made.uni"), "{}", said);
    s.out("the new closure", |l| l == "dot v2 add=12");
}

const ASYNC_COUNTER: &str = "import dev
import time

struct State {
    count: i64 = 0
}

async fn tick(): i64 {
    await time.sleep(20)
    return 1
}

async fn background() {
    await time.sleep(600000)
}

async fn main() {
    var state = dev.keep(State {})
    while state.count < 100000 {
        state.count += await tick()
        print(\"count {state.count}\")
        dev.checkpoint(mut state)
    }
}
";

/// An async `main` that hands its state over starts again with it when no other task is
/// alive, and the program starts from nothing, with the reason, when one is.
#[test]
fn an_async_main_keeps_its_state_when_it_is_alone() {
    let mut s = Session::start("async", &["dev", "a.uni"], &[("a.uni", ASYNC_COUNTER)]);
    s.out("the first line", |l| l == "count 1");
    s.edits("a.uni", &[("    count: i64 = 0\n", "    count: i64 = 0\n    step: i64 = 1000\n"), ("state.count += await tick()", "state.count += state.step + await tick()")]);
    let said = s.err("the restart of main", |l| l.contains("restarted"));
    assert!(said.contains("restarted `main`") && said.contains("state kept"), "{}", said);
    let n = number(&s.out("a count above a thousand", |l| number(l) > 1000));
    // With a task in the background, its values are of the old code: a fresh start.
    s.edit("a.uni", "    var state = dev.keep(State {})\n", "    const bg = background()\n    var state = dev.keep(State {})\n");
    s.err("main changed", |l| l.contains("restarted `main`"));
    s.edit("a.uni", "    step: i64 = 1000\n", "    step: i64 = 1000\n    extra: i64 = 0\n");
    let said = s.err("the fresh start", |l| l.contains("restarted:"));
    assert!(said.contains("another task was still running") && said.contains("state lost"), "{}", said);
    assert!(n > 1001, "{}", n);
    s.out("a count from the start", |l| l == "count 1001");
}

const SERVER: &str = "import http
import time

struct App {
    hits: i64 = 0
}

async fn hello(req: http.Request, app: shared mut App): http.Response {
    app.hits += 1
    return http.text(200, \"v1 hits={app.hits}\")
}

async fn slow(req: http.Request, app: shared mut App): http.Response {
    await time.sleep(1200)
    return http.text(200, \"slow v1\")
}

async fn main(): Result<void> {
    const app = shared mut App {}
    var r = http.Router {}
    r.get(\"/\", (req) => hello(req, app))
    r.get(\"/slow\", (req) => slow(req, app))
    const server = http.listen(PORT, http.Config {})?
    eprint(\"listening\")
    await server.serve(r)?
}
";

fn get(port: u16, path: &str) -> String {
    // A program that was just started again may not be listening yet.
    let started = Instant::now();
    let mut c = loop {
        match std::net::TcpStream::connect(("127.0.0.1", port)) {
            Ok(c) => break c,
            Err(e) if started.elapsed() > Duration::from_secs(10) => panic!("cannot connect: {}", e),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(c, "GET {} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n", path).unwrap();
    let mut text = String::new();
    let _ = c.read_to_string(&mut text);
    text.rsplit("\r\n\r\n").next().unwrap_or("").to_string()
}

#[test]
fn a_server_takes_new_handlers() {
    let port = 20000 + (std::process::id() % 20000) as u16;
    let source = SERVER.replace("PORT", &port.to_string());
    let mut s = Session::start("server", &["dev", "main.uni"], &[("main.uni", &source)]);
    s.err("the server", |l| l == "listening");
    assert_eq!(get(port, "/"), "v1 hits=1");
    assert_eq!(get(port, "/"), "v1 hits=2");
    // A request is in flight when the handlers change.
    let waiting = std::thread::spawn(move || get(port, "/slow"));
    std::thread::sleep(Duration::from_millis(200));
    s.edits("main.uni", &[("\"v1 hits={app.hits}\"", "\"v2 hits={app.hits}\""), ("\"slow v1\"", "\"slow v2\"")]);
    let said = s.err("the reload", |l| l.contains("reloaded main.uni"));
    assert!(said.contains("(state kept)"), "{}", said);
    // The next request gets the new code, and the state is as it was.
    assert_eq!(get(port, "/"), "v2 hits=3");
    // The one in flight finishes with the code it started with; the next gets the new.
    assert_eq!(waiting.join().unwrap(), "slow v1");
    assert_eq!(get(port, "/slow"), "slow v2");
    // A type's layout changes under a program that cannot hand its state over: it is
    // started again, and says why.
    s.edit("main.uni", "    hits: i64 = 0\n", "    hits: i64 = 0\n    label: String = \"x\"\n");
    let said = s.err("the restart", |l| l.contains("restarted:"));
    assert!(said.contains("`App` gained the field `label`") && said.contains("state lost"), "{}", said);
    assert_eq!(get(port, "/"), "v2 hits=1");
}

#[test]
fn watch_restarts_on_change() {
    let mut s = Session::start("watch", &["run", "--watch", "main.uni"], &[("main.uni", "import time\n\nfn main() {\n    print(\"one\")\n    time.sleep_blocking(60000)\n}\n")]);
    s.out("the first run", |l| l == "one");
    s.edit("main.uni", "\"one\"", "\"two\"");
    s.err("the restart", |l| l.contains("restarted after a change to main.uni"));
    s.out("the second run", |l| l == "two");
    // Errors are shown, and the last good build keeps running.
    s.edit("main.uni", "print(\"two\")", "print(\"two\"");
    s.err("the error", |l| l.contains("error[E0001]"));
    s.err("the note", |l| l.contains("the last good build keeps running"));
    s.edit("main.uni", "print(\"two\"", "print(\"three\")");
    s.out("the third run", |l| l == "three");
}

#[test]
fn ordinary_builds_have_no_reload_table() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for flags in [vec![], vec!["--release"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_uni")).current_dir(root).arg("build").args(&flags).args(["examples/24_notes_service", "--emit-c", "-o", "-"]).output().unwrap();
        let c = String::from_utf8_lossy(&out.stdout);
        assert!(c.contains("int main(") && !c.contains("uni_slot_v") && !c.contains("uni_dev_entry") && !c.contains("uni_dev_slot"), "a build with {:?} has reload code", flags);
    }
}

/// An asset changed, added or removed starts the program again under `uni dev` and
/// `uni run --watch`, which read the `assets` folder. §12.3/assets-run-build
#[test]
fn asset_changes_start_the_program_again() {
    let main = "@experimental import assets\nimport time\n\nfn main(): Result<void> {\n    print(assets.text(\"words.txt\")?)\n    time.sleep_blocking(60000)\n}\n";
    for (name, args) in [("assets-dev", vec!["dev", "main.uni"]), ("assets-watch", vec!["run", "--watch", "main.uni"])] {
        let mut s = Session::start(name, &args, &[("main.uni", main), ("assets/words.txt", "one")]);
        s.out("the first run", |l| l == "one");
        s.edit("assets/words.txt", "one", "two");
        s.err("the restart", |l| l.contains("words.txt"));
        s.out("the second run", |l| l == "two");
    }
}

const BODIES: &str = "@experimental import dev
import time

struct State {
    count: i64 = 0
    tag: String = \"t\"
}

fn pad(): i64 {
    return 1
}

fn boom(n: i64): i64 {
    const xs = [1, 2, 3]
    return xs[n]
}

fn unused_before(n: i64): String {
    return \"fresh {n}\"
}

fn size<T>(xs: List<T>): i64 {
    return xs.len
}

fn label(n: i64): String {
    return \"count {n}\"
}

fn main() {
    var state = dev.keep(State {})
    while state.count < 100000 {
        state.count += pad()
        print(label(state.count))
        time.sleep_blocking(20)
        dev.checkpoint(mut state)
    }
}
";

/// The line of `needle` in `text`, counted from 1.
fn line_of(text: &str, needle: &str) -> usize {
    text[..text.find(needle).unwrap()].matches('\n').count() + 1
}

/// A change inside function bodies is checked body by body and compiled alone; anything else
/// checks the whole program, as `uni run` would, and says why under `UNI_DEV_TIMINGS=1`.
/// Either way the program runs the new code, as if it had been built afresh.
/// §19/dev-fast, §19/dev-timings
#[test]
fn body_changes_are_checked_alone() {
    let mut s = Session::start_with("bodies", &["dev", "b.uni"], &[("b.uni", BODIES)], &[("UNI_DEV_TIMINGS", "1")]);
    s.out("the first line", |l| l == "count 1");
    // One body: no whole check, and the phases of the reload are given.
    s.edit("b.uni", "return \"count {n}\"", "return \"COUNT {n}\"");
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("checking the whole program"));
    assert!(said.contains("reloaded b.uni") && said.contains("(state kept)"), "{}", said);
    assert!(s.seen_err.iter().any(|l| l.contains("phases: watch") && l.contains("compile")), "{:?}", s.seen_err);
    let n = number(&s.out("the new label", |l| l.starts_with("COUNT ")));
    // A body that grows by a line moves the functions after it, which keep their code.
    s.edit("b.uni", "fn pad(): i64 {\n    return 1\n", "fn pad(): i64 {\n    const one = 1\n    return one\n");
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("checking the whole program"));
    assert!(said.contains("reloaded b.uni"), "{}", said);
    // One that grows past the room left after it moves them in the text too: they are
    // checked again, and still keep their code.
    s.edit("b.uni", "    const one = 1\n", &format!("    const one = 1\n    // {}\n", "x".repeat(300)));
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("checking the whole program"));
    assert!(said.contains("reloaded b.uni"), "{}", said);
    // A function the program never called before is called now.
    s.edit("b.uni", "return \"COUNT {n}\"", "return unused_before(n)");
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("checking the whole program"));
    assert!(said.contains("reloaded b.uni"), "{}", said);
    let m = number(&s.out("the fresh label", |l| l.starts_with("fresh ")));
    assert!(m > n, "the count started again: {} then {}", n, m);
    // A generic function's body: the whole program is checked again, and the reason given.
    s.edit("b.uni", "    return xs.len\n", "    return xs.len + 0\n");
    s.err("the reason", |l| l.contains("checking the whole program: a generic function changed"));
    s.err("the reload", |l| l.contains("reloaded b.uni") || l.contains("changed, but not"));
    // A signature: the same.
    s.edits("b.uni", &[("fn unused_before(n: i64): String {\n    return \"fresh {n}\"", "fn unused_before(n: i64, word: String): String {\n    return \"{word} {n}\""), ("return unused_before(n)", "return unused_before(n, \"again\")")]);
    s.err("the reason", |l| l.contains("checking the whole program: a declaration changed"));
    s.out("the label of the new signature", |l| l.starts_with("again "));
    // An error inside a body: shown as `uni run` shows it, and the old code keeps running.
    s.edit("b.uni", "return \"{word} {n}\"", "return \"{word} {n}\" + 1");
    s.err("the error", |l| l.contains("error["));
    s.err("the note", |l| l.contains("keeps running the last good code"));
    s.out("more output from the old code", |l| l.starts_with("again "));
    // A panic in a function that moved after it was loaded gives its line as it is now.
    s.edit("b.uni", "return \"{word} {n}\" + 1", "return \"{word} {boom(n)}\"");
    let text = std::fs::read_to_string(s.dir.join("b.uni")).unwrap();
    let at = format!("b.uni:{}:", line_of(&text, "xs[n]"));
    s.err("the panic", |l| l.contains("index") || l.contains("-->"));
    let place = s.err("where it was", |l| l.contains("-->"));
    assert!(place.contains(&at), "{} is not at {}", place, at);
}

const SHAPES: &str = "import dev
import time

struct Point {
    x: i64 = 1
    y: i64 = 2
}

fn describe(p: Point): String {
    return \"point {p.x}\"
}

fn main() {
    var p = dev.keep(Point {})
    var i = 0
    while i < 100000 {
        i += 1
        print(describe(p))
        time.sleep_blocking(20)
        dev.checkpoint(mut p)
    }
}
";

/// A changed type is never taken in body by body: its values are carried over, or the program
/// starts again, as the whole program's check decides.
#[test]
fn type_changes_check_the_whole_program() {
    let mut s = Session::start_with("shapes", &["dev", "s.uni"], &[("s.uni", SHAPES)], &[("UNI_DEV_TIMINGS", "1")]);
    s.out("the first line", |l| l == "point 1");
    s.edits("s.uni", &[("    y: i64 = 2\n", "    y: i64 = 2\n    z: i64 = 7\n"), ("return \"point {p.x}\"", "return \"point {p.x} {p.z}\"")]);
    s.err("the reason", |l| l.contains("checking the whole program: a declaration changed"));
    let said = s.err("the restart of main", |l| l.contains("restarted"));
    assert!(said.contains("gained the field `z`"), "{}", said);
    s.out("the new field", |l| l == "point 1 7");
    // And then a body again, alone.
    s.edit("s.uni", "return \"point {p.x} {p.z}\"", "return \"P {p.x} {p.z}\"");
    let said = s.err("the reload", |l| l.contains("reloaded") || l.contains("checking the whole program"));
    assert!(said.contains("reloaded s.uni"), "{}", said);
    s.out("the new label", |l| l == "P 1 7");
}
