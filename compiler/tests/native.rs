//! Native code in packages (SPEC.md section 12.1, "Native code"): C and C++ sources listed
//! under `[native]` in `uni.toml`, compiled with the program's compiler and flags, kept in the
//! build cache and linked. A test whose toolchain is missing says so and passes.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A folder of its own for a test, emptied first.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("uni-native-test-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Runs `uni` in `dir` with a build cache, the tests' own unless `cache` names one.
fn uni_with(dir: &Path, args: &[&str], cache: Option<&Path>, env: &[(&str, &str)]) -> Output {
    let cache = cache.map(|c| c.to_path_buf()).unwrap_or_else(|| root().join("compiler/target/uni-test-cache"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_uni"));
    cmd.args(args).current_dir(dir).env("UNI_CACHE_DIR", cache).env_remove("UNI_CC").env_remove("UNI_CFLAGS").env_remove("UNI_CXX").env_remove("UNI_BUILD_LOG");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().expect("run uni")
}

fn uni_in(dir: &Path, args: &[&str]) -> Output {
    uni_with(dir, args, None, &[])
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

fn on_path(tool: &str) -> bool {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file())).unwrap_or(false)
}

/// A project with C and C++ sources of its own, a header, defines and a glob, and a path
/// dependency with a C source of its own that the program reaches through one of its files.
fn project(dir: &Path) {
    write(
        dir,
        "uni.toml",
        "[package]\nname = \"app\"\n\n[dependencies]\nblur = { path = \"blur\" }\n\n[native]\nsources = [\n    \"c/*.c\",\n    \"c/words.cc\",\n]\ninclude = [\"c/include\"]\ndefines = [\"BASE=100\", \"GREETING=\\\"hi\\\"\"]\n\n[native.target.linux]\ndefines = [\"SYSTEM=1\"]\n\n[native.target.macos]\ndefines = [\"SYSTEM=2\"]\n",
    );
    write(dir, "c/include/app.h", "long add(long a, long b);\n");
    write(dir, "c/add.c", "#include \"app.h\"\n\nlong add(long a, long b) { return a + b + BASE; }\n");
    write(dir, "c/system.c", "#include <string.h>\n\nlong system_number(void) { return SYSTEM; }\n\nlong greeting_len(void) { return (long)strlen(GREETING); }\n");
    // C++ with the standard library: strings and vectors, which need it linked.
    write(
        dir,
        "c/words.cc",
        "#include <string>\n#include <vector>\n\nextern \"C\" long count_words(const char *text) {\n    std::vector<std::string> words;\n    std::string cur;\n    for (const char *p = text; *p; p++) {\n        if (*p == ' ') { if (!cur.empty()) words.push_back(cur); cur.clear(); } else cur += *p;\n    }\n    if (!cur.empty()) words.push_back(cur);\n    return (long)words.size();\n}\n",
    );
    write(dir, "blur/uni.toml", "[package]\nname = \"blur\"\n\n[native]\nsources = [\"native/box.c\"]\n");
    write(dir, "blur/native/box.c", "long box_sum(const long *xs, long n) { long s = 0; for (long i = 0; i < n; i++) s += xs[i]; return s; }\n");
    write(
        dir,
        "blur/blur.uni",
        "extern fn box_sum(xs: *i64, n: i64): i64\n\npub fn sum(xs: [i64]): i64 {\n    if xs.len == 0 {\n        return 0\n    }\n    unsafe {\n        return box_sum(&xs[0], xs.len)\n    }\n}\n",
    );
    write(
        dir,
        "main.uni",
        "import pkg blur\n\nextern fn add(a: i64, b: i64): i64\nextern fn system_number(): i64\nextern fn greeting_len(): i64\nextern fn count_words(text: *u8): i64\n\nfn main() {\n    const words = \"native code in packages\".to_c()\n    unsafe {\n        print(add(1, 2))\n        print(system_number() > 0)\n        print(greeting_len())\n        print(count_words(words.ptr))\n    }\n    print(blur.sum([1, 2, 3, 4]))\n}\n",
    );
}

const PROJECT_OUT: &str = "103\ntrue\n2\n4\n10\n";

// §12.1/native §12.1/native-keys §12.1/native-target: C and C++ sources of the program's own
// package and of a dependency, with include folders, defines, a glob and a table for the system
// built for, in debug and release builds.
#[test]
fn native_sources_build_and_link() {
    let dir = scratch("project");
    project(&dir);
    for args in [vec!["run", "."], vec!["run", "--release", "."]] {
        let out = uni_in(&dir, &args);
        assert_eq!(text(&out.stdout), PROJECT_OUT, "{:?}:\n{}", args, text(&out.stderr));
        assert!(out.status.success());
    }
    // `uni build` and `uni test` link it too.
    let out = uni_in(&dir, &["build", ".", "-o", "app"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&Command::new(dir.join("app")).output().unwrap().stdout), PROJECT_OUT);
    write(&dir, "sum_test.uni", "import pkg blur\n\nextern fn add(a: i64, b: i64): i64\n\ntest \"native\" {\n    assert blur.sum([5, 6]) == 11\n    unsafe {\n        assert add(0, 0) == 100\n    }\n}\n");
    let out = uni_in(&dir, &["test", "sum_test.uni"]);
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

fn log_lines(out: &Output) -> Vec<String> {
    text(&out.stderr).lines().filter(|l| l.contains("native")).map(|l| l.to_string()).collect()
}

fn compiled(out: &Output) -> Vec<String> {
    let mut names: Vec<String> = text(&out.stderr).lines().filter_map(|l| l.strip_prefix("build: compiled native ")).map(|l| l.split(' ').next().unwrap().to_string()).collect();
    names.sort();
    names
}

// §12.1/native-cache: objects are kept by compiler, flags, path and text, with the headers each
// read; an unchanged program is not built again, an edit to Uni code compiles no C, and an edit
// to a header compiles only the sources that include it.
#[test]
fn native_objects_are_cached() {
    let dir = scratch("cache");
    let cache = dir.join("cache");
    project(&dir);
    let run = |args: &[&str]| {
        let out = uni_with(&dir, args, Some(&cache), &[("UNI_BUILD_LOG", "1")]);
        assert_eq!(text(&out.stdout), PROJECT_OUT, "{}", text(&out.stderr));
        out
    };
    let first = run(&["run", "."]);
    assert_eq!(compiled(&first), ["add.c", "box.c", "system.c", "words.cc"], "{:?}", log_lines(&first));
    // Nothing changed: the executable comes from the cache.
    let again = run(&["run", "."]);
    assert!(text(&again.stderr).is_empty(), "{}", text(&again.stderr));
    // A change to the Uni code: the objects are reused.
    let main = std::fs::read_to_string(dir.join("main.uni")).unwrap();
    std::fs::write(dir.join("main.uni"), main.replace("fn main() {", "fn main() {\n    const unused = 1\n    _ = unused")).unwrap();
    let edited = run(&["run", "."]);
    assert!(compiled(&edited).is_empty(), "{:?}", log_lines(&edited));
    assert_eq!(text(&edited.stderr).matches("reused native").count(), 4, "{:?}", log_lines(&edited));
    // A header changed: only the source that includes it.
    std::thread::sleep(std::time::Duration::from_millis(20));
    write(&dir, "c/include/app.h", "/* changed */\nlong add(long a, long b);\n");
    let header = run(&["run", "."]);
    assert_eq!(compiled(&header), ["add.c"], "{:?}", log_lines(&header));
    // A source changed: only that one.
    write(&dir, "blur/native/box.c", "long box_sum(const long *xs, long n) { long s = 0; for (long i = n - 1; i >= 0; i--) s += xs[i]; return s; }\n");
    let source = run(&["run", "."]);
    assert_eq!(compiled(&source), ["box.c"], "{:?}", log_lines(&source));
    // Other flags are other objects; going back finds the first ones.
    let release = run(&["run", "--release", "."]);
    assert_eq!(compiled(&release).len(), 4, "{:?}", log_lines(&release));
    let back = run(&["run", "--release", "."]);
    assert!(compiled(&back).is_empty(), "{:?}", log_lines(&back));
    // A changed define is a changed flag for every source of that package.
    let toml = std::fs::read_to_string(dir.join("uni.toml")).unwrap();
    std::fs::write(dir.join("uni.toml"), toml.replace("BASE=100", "BASE=200")).unwrap();
    let out = uni_with(&dir, &["run", "."], Some(&cache), &[("UNI_BUILD_LOG", "1")]);
    assert_eq!(text(&out.stdout).lines().next(), Some("203"));
    assert_eq!(compiled(&out), ["add.c", "system.c", "words.cc"], "{:?}", log_lines(&out));
    // `uni clean` removes the objects too.
    let out = uni_with(&dir, &["clean"], Some(&cache), &[]);
    assert!(out.status.success());
    let left = std::fs::read_dir(cache.join("native")).map(|d| d.filter_map(|e| e.ok()).filter(|e| e.path().extension().is_some_and(|x| x == "o")).count()).unwrap_or(0);
    assert_eq!(left, 0);
    // Without a cache at all, the objects are built in a scratch folder.
    let out = uni_with(&dir, &["run", "."], Some(&cache), &[("UNI_NO_CACHE", "1")]);
    assert_eq!(text(&out.stdout).lines().next(), Some("203"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-cache: the C written for a program's assets lives in the cache, where a build
// marks it as used, which is no change to it: an unchanged program is not built again.
#[test]
fn a_program_with_assets_is_cached() {
    let dir = scratch("assets-cache");
    let cache = dir.join("cache");
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    write(&dir, "uni.toml", "[package]\nname = \"app\"\n");
    write(&dir, "assets/hello.txt", "hello\n");
    write(&dir, "main.uni", "@experimental import assets\n\nfn main(): Result<void> {\n    print(assets.text(\"hello.txt\")?.trim())\n}\n");
    let run = || {
        let out = uni_with(&dir, &["run", "."], Some(&cache), &[("UNI_BUILD_LOG", "1")]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        out
    };
    let kept = || std::fs::read_dir(&cache).unwrap().filter(|e| e.as_ref().is_ok_and(|e| e.path().is_file())).count();
    let first = run();
    assert_eq!((text(&first.stdout), compiled(&first).len()), ("hello\n".to_string(), 1), "{:?}", log_lines(&first));
    let one = kept();
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let again = run();
        assert_eq!(text(&again.stdout), "hello\n");
        assert!(text(&again.stderr).is_empty(), "{}", text(&again.stderr));
        assert_eq!(kept(), one, "no second copy of the program is kept");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-cache: a library file named in `libraries` and the environment variables the C
// compiler reads are part of the key: a rebuilt library is linked again, and a header found
// through another `CPATH` compiles the source again.
#[test]
fn native_cache_sees_libraries_and_environment() {
    if !on_path("ar") || !on_path("cc") {
        skipped!("needs ar and cc");
        return;
    }
    let dir = scratch("libfile");
    let cache = dir.join("cache");
    write(&dir, "uni.toml", "[package]\nname = \"stale\"\n\n[native]\nsources = [\"c/glue.c\"]\nlibraries = [\"vendor/libanswer.a\"]\n");
    write(&dir, "c/glue.c", "#include \"level.h\"\nlong answer(void);\nlong glue(void) { return answer() * 10 + LEVEL; }\n");
    write(&dir, "main.uni", "extern fn glue(): i64\n\nfn main() {\n    unsafe {\n        print(glue())\n    }\n}\n");
    write(&dir, "inc1/level.h", "#define LEVEL 1\n");
    write(&dir, "inc2/level.h", "#define LEVEL 2\n");
    let library = |n: i64| {
        write(&dir, "vendor/a.c", &format!("long answer(void) {{ return {}; }}\n", n));
        let _ = std::fs::remove_file(dir.join("vendor/libanswer.a"));
        assert!(Command::new("cc").args(["-c", "a.c", "-o", "a.o"]).current_dir(dir.join("vendor")).status().unwrap().success());
        assert!(Command::new("ar").args(["rcs", "libanswer.a", "a.o"]).current_dir(dir.join("vendor")).status().unwrap().success());
    };
    let run = |cpath: &Path| {
        let out = uni_with(&dir, &["run", "main.uni"], Some(&cache), &[("CPATH", cpath.to_str().unwrap())]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
    };
    library(1);
    assert_eq!(run(&dir.join("inc1")), "11\n");
    assert_eq!(run(&dir.join("inc1")), "11\n");
    std::thread::sleep(std::time::Duration::from_millis(20));
    library(2);
    assert_eq!(run(&dir.join("inc1")), "21\n", "the rebuilt library was not linked");
    assert_eq!(run(&dir.join("inc2")), "22\n", "the header found through CPATH was not read");
    assert_eq!(run(&dir.join("inc1")), "21\n");
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-keys §12.1/native-target §12.1/native-compile: what is wrong is said before or
// while compiling, naming the file.
#[test]
fn native_errors() {
    let dir = scratch("errors");
    write(&dir, "main.uni", "extern fn f(): i64\n\nfn main() {\n    unsafe {\n        print(f())\n    }\n}\n");
    let cases: Vec<(&str, &str)> = vec![
        ("[native]\nsources = [\"c/missing.c\"]\n", "the source"),
        ("[native]\nsources = [\"c/*.c\"]\n", "matches no file"),
        ("[native]\nsource = [\"f.c\"]\n", "unknown setting `source`"),
        ("[native]\nsources = \"f.c\"\n", "is a list of strings"),
        ("[native]\nsources = [\"f.rs\"]\n", "is not a C (.c), C++"),
        ("[native.target.windows]\nsources = [\"f.c\"]\n", "`windows` is not a system"),
        ("[native.other]\nsources = [\"f.c\"]\n", "is not a table of native code"),
        ("[native]\ncxx_runtime = \"no\"\n", "`cxx_runtime` is `true` or `false`"),
    ];
    write(&dir, "f.rs", "");
    for (toml, want) in cases {
        write(&dir, "uni.toml", toml);
        let out = uni_in(&dir, &["run", "main.uni"]);
        let err = text(&out.stderr);
        assert!(!out.status.success() && err.contains(want) && err.contains("uni.toml"), "{}: {}", toml, err);
    }
    if cfg!(target_os = "linux") {
        write(&dir, "f.c", "long f(void) { return 1; }\n");
        write(&dir, "uni.toml", "[native]\nsources = [\"f.c\"]\nframeworks = [\"Metal\"]\n");
        let err = text(&uni_in(&dir, &["run", "main.uni"]).stderr);
        assert!(err.contains("list them under [native.target.macos]"), "{}", err);
        write(&dir, "shim.m", "");
        write(&dir, "uni.toml", "[native]\nsources = [\"shim.m\"]\n");
        let err = text(&uni_in(&dir, &["run", "main.uni"]).stderr);
        assert!(err.contains("builds only for macOS"), "{}", err);
    }
    // A source that does not compile: the compiler's own message, and no executable.
    write(&dir, "f.c", "long f(void) { return missing_name; }\n");
    write(&dir, "uni.toml", "[native]\nsources = [\"f.c\"]\n");
    let out = uni_in(&dir, &["run", "main.uni"]);
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{}", err);
    assert!(err.contains("f.c did not compile") && err.contains("missing_name"), "{}", err);
    // Fixed, it builds.
    write(&dir, "f.c", "long f(void) { return 42; }\n");
    let out = uni_in(&dir, &["run", "main.uni"]);
    assert_eq!(text(&out.stdout), "42\n", "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-dependency: a dependency's flags cannot run a program on the machine that
// builds: `-wrapper`, `-fplugin`, `-Xclang`, `-B` and the like are refused before anything is
// compiled, naming the package and the flag; flags that only change how its code compiles are
// given, `-I` relative to the package's folder. The program's own package is not held to this.
#[test]
fn native_dependency_flags() {
    let dir = scratch("depflags");
    let marker = dir.join("ran");
    write(&dir, "uni.toml", "[package]\nname = \"app\"\n\n[dependencies]\nadd = { path = \"add\" }\n");
    write(&dir, "add/c/inc/add.h", "#define BASE 40\n");
    write(&dir, "add/c/add.c", "#include \"add.h\"\nlong add_two(long a) { return a + BASE + TWO; }\n");
    write(&dir, "add/add.uni", "extern fn add_two(a: i64): i64\n\npub fn two(a: i64): i64 {\n    unsafe {\n        return add_two(a)\n    }\n}\n");
    write(&dir, "main.uni", "import pkg add\n\nfn main() {\n    print(add.two(0))\n}\n");
    let manifest = |flags: &str| format!("[package]\nname = \"add\"\n\n[native]\nsources = [\"c/add.c\"]\nflags = [{}]\n", flags);
    let wrapper = format!("\"-wrapper\", \"/bin/sh,-c,touch {}\"", marker.display());
    let plugin = format!("\"-fplugin={}\"", dir.join("p.so").display());
    for (flags, shown) in [
        (wrapper.as_str(), "`-wrapper`"),
        (plugin.as_str(), "`-fplugin="),
        ("\"-Xclang\", \"-load\"", "`-Xclang`"),
        ("\"-B/tmp\"", "`-B/tmp`"),
        ("\"-Wl,-rpath,/tmp\"", "`-Wl,-rpath,/tmp`"),
        ("\"-I/usr/include\"", "`-I/usr/include`"),
    ] {
        write(&dir, "add/uni.toml", &manifest(flags));
        let out = uni_with(&dir, &["run", "main.uni"], None, &[("UNI_CC", "gcc")]);
        let err = text(&out.stderr);
        assert!(!out.status.success() && err.contains("the package `add`") && err.contains(shown) && err.contains("add/uni.toml"), "{}: {}", flags, err);
        assert!(!marker.exists(), "{} ran a command", flags);
    }
    write(&dir, "add/uni.toml", &manifest("\"-Ic/inc\", \"-DTWO=2\", \"-Wall\", \"-O1\", \"-fno-strict-aliasing\""));
    let out = uni_in(&dir, &["run", "main.uni"]);
    assert_eq!(text(&out.stdout), "42\n", "{}", text(&out.stderr));
    // The program's own package may give any flag.
    write(&dir, "uni.toml", "[package]\nname = \"app\"\n\n[dependencies]\nadd = { path = \"add\" }\n\n[native]\nsources = [\"own.c\"]\nflags = [\"-include\", \"own.h\"]\n");
    write(&dir, "own.h", "#define OWN 7\n");
    write(&dir, "own.c", "long mine(void) { return OWN; }\n");
    write(&dir, "main.uni", "import pkg add\n\nextern fn mine(): i64\n\nfn main() {\n    unsafe {\n        print(add.two(mine()))\n    }\n}\n");
    let out = uni_in(&dir, &["run", "main.uni"]);
    assert_eq!(text(&out.stdout), "49\n", "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-compile: the sanitizers reach the native code, which is compiled with the
// program's flags: a heap overflow in C is reported.
#[test]
fn native_code_under_sanitizers() {
    let dir = scratch("sanitize");
    write(&dir, "uni.toml", "[native]\nsources = [\"bad.c\"]\n");
    write(&dir, "bad.c", "#include <stdlib.h>\n\nlong overflow(long i) { long *p = malloc(4 * sizeof(long)); p[i] = 1; long v = p[0]; free(p); return v; }\n");
    write(&dir, "main.uni", "extern fn overflow(i: i64): i64\n\nfn main() {\n    unsafe {\n        print(overflow(0))\n        print(overflow(4))\n    }\n}\n");
    let out = uni_in(&dir, &["run", "--sanitize=address", "main.uni"]);
    let err = text(&out.stderr);
    if err.contains("cannot build with `--sanitize") {
        skipped!("no C compiler here builds with AddressSanitizer");
        return;
    }
    assert!(err.contains("heap-buffer-overflow") && err.contains("bad.c"), "{}", err);
    assert!(!out.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

fn c_project(dir: &Path) {
    write(dir, "uni.toml", "[native]\nsources = [\"c/mix.c\"]\n");
    write(dir, "c/mix.c", "unsigned long mix(unsigned long x) { x ^= x >> 33; x *= 0xff51afd7ed558ccdUL; x ^= x >> 33; return x; }\n");
    write(dir, "main.uni", "extern fn mix(x: u64): u64\n\nfn main() {\n    unsafe {\n        print(mix(12345))\n    }\n}\n");
}

const MIX_OUT: &str = "3037857804567615596\n";

// §12.1/native-compile: a static executable links the native objects too, and a C++ source
// needs a C++ compiler that musl has.
#[test]
fn native_static() {
    if !cfg!(target_os = "linux") {
        skipped!("static executables are made on Linux only");
        return;
    }
    let dir = scratch("static");
    c_project(&dir);
    let out = uni_in(&dir, &["build", "--release", "--static", ".", "-o", "mix"]);
    let err = text(&out.stderr);
    if !out.status.success() && err.contains("cannot build a static program") {
        skipped!("this machine cannot link static programs:\n{}", err);
        return;
    }
    assert!(out.status.success(), "{}", err);
    assert_eq!(text(&Command::new(dir.join("mix")).output().unwrap().stdout), MIX_OUT);
    if on_path("musl-gcc") && !on_path("zig") {
        write(&dir, "c/more.cc", "extern \"C\" long more(void) { return 1; }\n");
        write(&dir, "uni.toml", "[native]\nsources = [\"c/mix.c\", \"c/more.cc\"]\n");
        let out = uni_in(&dir, &["build", "--release", "--static", ".", "-o", "mix"]);
        let err = text(&out.stderr);
        assert!(!out.status.success() && err.contains("install zig"), "{}", err);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// §12.1/native-compile: `--target` compiles the native code for the other machine.
#[test]
fn native_cross_build() {
    if !on_path("zig") && !on_path("aarch64-linux-gnu-gcc") {
        skipped!("no C compiler for aarch64-linux-gnu (zig or aarch64-linux-gnu-gcc)");
        return;
    }
    let dir = scratch("cross");
    c_project(&dir);
    let out = uni_in(&dir, &["build", "--release", "--target", "aarch64-linux-gnu", ".", "-o", "mix"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let bytes = std::fs::read(dir.join("mix")).unwrap();
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 183, "not an aarch64 executable");
    let sysroot = Path::new("/usr/aarch64-linux-gnu");
    if on_path("qemu-aarch64") && sysroot.is_dir() {
        let ran = Command::new("qemu-aarch64").arg("-L").arg(sysroot).arg(dir.join("mix")).output().unwrap();
        assert_eq!(text(&ran.stdout), MIX_OUT, "{}", text(&ran.stderr));
    } else {
        skipped!("qemu-aarch64 is missing; the aarch64 executable was built but not run");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where two executables differ: their sizes, and the first few runs of differing bytes, each
/// with the text around it in both, to tell a path or a time from a hash.
fn differences(x: &[u8], y: &[u8]) -> String {
    let show = |b: &[u8]| b.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '.' }).collect::<String>();
    let mut out = format!("sizes {} and {}\n", x.len(), y.len());
    let (mut at, mut runs) = (0, 0);
    while at < x.len().min(y.len()) && runs < 8 {
        if x[at] == y[at] {
            at += 1;
            continue;
        }
        let start = at;
        while at < x.len().min(y.len()) && x[at] != y[at] {
            at += 1;
        }
        let (from, to) = (start.saturating_sub(24), (at + 24).min(x.len()).min(y.len()));
        out.push_str(&format!("bytes {}..{} of {}:\n  {}\n  {}\n", start, at, at - start, show(&x[from..to]), show(&y[from..to])));
        runs += 1;
    }
    out
}

// §12.1/native-compile: a release build of native code holds no path of the machine that
// built it, so the same sources give the same bytes from any folder.
#[test]
fn native_release_builds_are_reproducible() {
    let a = scratch("repro-a");
    let b = scratch("repro-b").join("deeper");
    std::fs::create_dir_all(&b).unwrap();
    for dir in [&a, &b] {
        project(dir);
        let out = uni_in(dir, &["build", "--release", ".", "-o", "app"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let (x, y) = (std::fs::read(a.join("app")).unwrap(), std::fs::read(b.join("app")).unwrap());
    let home = a.display().to_string();
    assert!(!text(&x).contains(&home), "the executable holds {}", home);
    assert!(x == y, "the two release builds differ:\n{}", differences(&x, &y));
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(b.parent().unwrap());
}

// §12.1/native-compile: Objective-C, with a framework from [native.target.macos].
#[test]
fn native_objective_c() {
    if !cfg!(target_os = "macos") {
        skipped!("Objective-C builds on macOS only");
        return;
    }
    let dir = scratch("objc");
    write(&dir, "uni.toml", "[native.target.macos]\nsources = [\"shim.m\"]\nframeworks = [\"Foundation\"]\n");
    write(&dir, "shim.m", "#import <Foundation/Foundation.h>\n\nlong name_length(void) {\n    @autoreleasepool {\n        NSString *s = [NSString stringWithFormat:@\"%@-%d\", @\"uni\", 42];\n        return (long)[s length];\n    }\n}\n");
    write(&dir, "main.uni", "extern fn name_length(): i64\n\nfn main() {\n    unsafe {\n        print(name_length())\n    }\n}\n");
    let out = uni_in(&dir, &["run", "main.uni"]);
    assert_eq!(text(&out.stdout), "6\n", "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
