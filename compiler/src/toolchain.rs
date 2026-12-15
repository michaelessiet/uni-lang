//! Which C compiler builds a program when the usual one will not do: with sanitizers
//! (`--sanitize`), as a static executable (`--static`), or for another machine (`--target`),
//! Android among them, with the Android NDK's clang, and iOS, with Xcode's.
//!
//! Each choice is tried once with a small C program before the real build, so a missing
//! library or cross compiler is reported by name rather than as a failed C compile. A choice
//! that worked is remembered in the build cache (`probes/`), keyed by the compiler's identity
//! and flags.

use std::path::Path;
use std::process::Command;

use crate::{cache, ui, BuildOptions};

/// The sanitizers `--sanitize` takes, in the order they are written in flags.
pub const SANITIZERS: &[&str] = &["address", "undefined", "thread", "leak"];

/// A C compiler chosen for a build.
#[derive(Clone, Debug)]
pub struct Cc {
    /// The command, such as `musl-gcc`, `aarch64-linux-gnu-gcc` or `zig`.
    pub program: String,
    /// Arguments that come before every other: `cc -target aarch64-linux-gnu` for zig,
    /// `--target=... --sysroot=...` for clang.
    pub args: Vec<String>,
    /// The operating system the executable runs on: `linux`, `macos`, `ios` or `android`.
    pub os: &'static str,
    /// The target triple, when the executable is for another machine.
    pub target: Option<String>,
}

impl Cc {
    /// The command line as people would type it, for messages.
    pub fn shown(&self) -> String {
        let mut parts = vec![self.program.clone()];
        parts.extend(self.args.iter().cloned());
        parts.join(" ")
    }
}

/// The operating system `uni` itself runs on.
pub fn host_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

/// The operating system a build's executable runs on.
pub fn target_os(opts: &BuildOptions) -> &'static str {
    opts.cc.as_ref().map(|c| c.os).unwrap_or_else(host_os)
}

/// The Apple platform a build's Metal library is compiled for: macOS, iOS or its simulator;
/// `None` for other systems.
pub fn metal_platform(opts: &BuildOptions) -> Option<crate::metallib::Platform> {
    let abi = opts.cc.as_ref().and_then(|c| c.target.as_deref()).and_then(|t| parse_target(t).ok()).map(|t| t.abi).unwrap_or_default();
    crate::metallib::Platform::of(target_os(opts), &abi)
}

/// Reads `--sanitize=LIST`: names separated by commas, `asan`, `ubsan`, `tsan` and `lsan`
/// accepted too. The result is in the order of `SANITIZERS`, without repeats.
pub fn parse_sanitize(text: &str) -> Result<Vec<String>, String> {
    let mut found = vec![];
    for name in text.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let name = match name {
            "asan" => "address",
            "ubsan" => "undefined",
            "tsan" => "thread",
            "lsan" => "leak",
            n => n,
        };
        if !SANITIZERS.contains(&name) {
            return Err(format!("`--sanitize` takes address, undefined, thread and leak, separated by commas; found `{}`", name));
        }
        found.push(name);
    }
    if found.is_empty() {
        return Err("`--sanitize` needs at least one of address, undefined, thread and leak, as in `--sanitize=address,undefined`".into());
    }
    if found.contains(&"thread") && (found.contains(&"address") || found.contains(&"leak")) {
        return Err("`--sanitize=thread` cannot be combined with `address` or `leak` in one build; build once with each".into());
    }
    Ok(SANITIZERS.iter().filter(|s| found.contains(s)).map(|s| s.to_string()).collect())
}

/// A machine to build for, from a triple such as `aarch64-linux-gnu`,
/// `x86_64-unknown-linux-musl` or `aarch64-apple-darwin`.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub triple: String,
    /// `x86_64`, `aarch64` or `riscv64`.
    pub arch: String,
    pub os: &'static str,
    /// `gnu` or `musl` on Linux; `sim` for iOS's simulator; empty on macOS, iOS devices and
    /// Android.
    pub abi: String,
    /// For Android, the oldest version the program runs on, as an API level.
    pub api: u32,
}

/// The oldest Android a program runs on unless its triple says (`aarch64-linux-android31`):
/// Android 10, API level 29, the first that requires Vulkan 1.1 of 64-bit devices, which the
/// `ui` renderer draws with (docs/proposals/platforms.md, section 2).
pub const ANDROID_API: u32 = 29;

/// The oldest iOS a program runs on: iOS 16, as the table of minimums in
/// docs/proposals/platforms.md says (section 2, under decision 0023).
pub const IOS_VERSION: &str = "16.0";

impl Target {
    /// Whether this is the machine `uni` runs on, so the usual C compiler builds for it.
    fn is_host(&self) -> bool {
        let host_abi = if cfg!(target_os = "linux") { if cfg!(target_env = "musl") { "musl" } else { "gnu" } } else { "" };
        !matches!(self.os, "android" | "ios") && self.arch == std::env::consts::ARCH && self.os == host_os() && self.abi == host_abi
    }

    /// The triple as zig names it: `aarch64-linux-gnu`, `x86_64-macos`.
    fn zig(&self) -> String {
        match self.os {
            "android" => format!("{}-linux-android", self.arch),
            "macos" => format!("{}-macos", self.arch),
            "ios" if self.abi == "sim" => format!("{}-ios-simulator", self.arch),
            "ios" => format!("{}-ios", self.arch),
            _ => format!("{}-linux-{}", self.arch, self.abi),
        }
    }
}

/// Short names for targets: `android` and `ios` are a phone's or tablet's processor, `aarch64`.
const SHORT_NAMES: &[(&str, &str)] = &[("android", "aarch64-linux-android"), ("ios", "aarch64-apple-ios")];

pub fn parse_target(triple: &str) -> Result<Target, String> {
    let lower = triple.to_ascii_lowercase();
    if let Some((_, full)) = SHORT_NAMES.iter().find(|(short, _)| *short == lower) {
        return parse_target(full);
    }
    let parts: Vec<&str> = lower.split('-').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return Err(format!("`{}` is not a target triple; write one such as aarch64-linux-gnu, x86_64-linux-musl or aarch64-apple-darwin", triple));
    }
    let has = |w: &str| parts[1..].iter().any(|p| p.starts_with(w));
    if has("windows") || has("mingw") || has("w64") || has("msvc") || has("cygwin") || has("win32") {
        return Err(format!(
            "Uni cannot build for Windows (`{}`) yet: its runtime uses POSIX threads, sockets, processes and `dlopen`, and has no Windows code. Build for Linux and run the program under WSL",
            triple
        ));
    }
    let arch = match parts[0] {
        "arm64" | "aarch64" => "aarch64",
        "x86_64" | "amd64" | "x64" => "x86_64",
        "riscv64" | "riscv64gc" => "riscv64",
        other => {
            return Err(format!("Uni does not build for `{}` machines; it builds for x86_64, aarch64 and riscv64 (64-bit) ones", other));
        }
    };
    let mut api = 0;
    let (os, abi) = if has("android") {
        // The API level is the number after `android`, if any.
        let last = parts.last().copied().unwrap_or("");
        let digits = last.strip_prefix("androideabi").or_else(|| last.strip_prefix("android")).unwrap_or("");
        api = if digits.is_empty() { ANDROID_API } else { digits.parse().map_err(|_| format!("`{}` is not a target triple; an Android one ends in `android` and an API level, as in aarch64-linux-android{}", triple, ANDROID_API))? };
        if api < ANDROID_API {
            return Err(format!("Uni builds for Android {} (API level {}) and later; `{}` asks for API level {}", android_version(ANDROID_API), ANDROID_API, triple, api));
        }
        if arch == "riscv64" {
            return Err(format!("Uni does not build for `{}`: Android runs on aarch64 and x86_64 (64-bit) here", triple));
        }
        ("android", "")
    } else if has("linux") {
        let abi = parts.last().copied().filter(|a| a.starts_with("musl") || a.starts_with("gnu")).map(|a| if a.starts_with("musl") { "musl" } else { "gnu" }).unwrap_or("gnu");
        ("linux", abi)
    } else if has("tvos") || has("watchos") || has("visionos") || has("xros") {
        return Err(format!("Uni cannot build for `{}`: of Apple's systems it builds for macOS and iOS (aarch64-apple-darwin, aarch64-apple-ios), not tvOS, watchOS or visionOS", triple));
    } else if has("ios") {
        ("ios", ios_abi(triple, &parts, arch)?)
    } else if has("darwin") || has("macos") || has("apple") {
        if arch == "riscv64" {
            return Err(format!("`{}` is not a macOS machine; macOS runs on x86_64 and aarch64 (arm64)", triple));
        }
        ("macos", "")
    } else {
        return Err(format!("Uni does not build for `{}`: its runtime supports Linux, macOS, iOS and Android, so the triple must name one (as in aarch64-linux-gnu, aarch64-apple-darwin, aarch64-apple-ios or aarch64-linux-android)", triple));
    };
    let triple = match os {
        "android" => format!("{}-linux-android{}", arch, api),
        "ios" => format!("{}-apple-ios{}", arch, if abi == "sim" { "-sim" } else { "" }),
        _ => triple.to_string(),
    };
    Ok(Target { triple, arch: arch.into(), os, abi: abi.into(), api })
}

/// Whether an iOS triple is for the simulator (`sim`) or a device (empty): `aarch64-apple-ios`
/// for iPhones and iPads, `aarch64-apple-ios-sim` for the simulator on an Apple silicon Mac and
/// `x86_64-apple-ios-sim` for it on an Intel one, as Rust names them; `arm64` and `-simulator`
/// are taken too.
fn ios_abi(triple: &str, parts: &[&str], arch: &str) -> Result<&'static str, String> {
    let names = "aarch64-apple-ios, aarch64-apple-ios-sim or x86_64-apple-ios-sim";
    let at = parts.iter().position(|p| p.starts_with("ios")).unwrap_or(0);
    if parts[at] != "ios" {
        return Err(format!("`{}` names a version of iOS; Uni builds for iOS {} and later, and its triples name none: {}", triple, IOS_VERSION.trim_end_matches(".0"), names));
    }
    let rest = &parts[at + 1..];
    if rest.first().is_some_and(|p| p.starts_with("macabi")) {
        return Err(format!("Uni does not build for `{}`: Mac Catalyst apps are not supported; build for macOS (aarch64-apple-darwin)", triple));
    }
    let sim = match rest {
        [] => false,
        ["sim"] | ["simulator"] => true,
        _ => return Err(format!("`{}` is not a target triple; one for iOS is {}", triple, names)),
    };
    match (arch, sim) {
        ("aarch64", _) | ("x86_64", true) => Ok(if sim { "sim" } else { "" }),
        ("x86_64", false) => Err(format!(
            "`{}` would be an iPhone with an Intel processor, and there is none: iPhones and iPads are aarch64-apple-ios, and x86_64 is the simulator on an Intel Mac, x86_64-apple-ios-sim",
            triple
        )),
        _ => Err(format!("`{}` is not an iOS machine; iOS runs on aarch64 (arm64), and its simulator on aarch64 and x86_64", triple)),
    }
}

/// The SDK an iOS target is built with, as `xcrun --sdk` names it.
pub fn ios_sdk(t: &Target) -> &'static str {
    if t.abi == "sim" {
        "iphonesimulator"
    } else {
        "iphoneos"
    }
}

/// The triple clang builds an iOS target with, which names the oldest iOS the program runs on
/// too: `arm64-apple-ios16.0`, `arm64-apple-ios16.0-simulator`.
pub fn ios_clang_target(t: &Target) -> String {
    let arch = if t.arch == "aarch64" { "arm64" } else { t.arch.as_str() };
    format!("{}-apple-ios{}{}", arch, IOS_VERSION, if t.abi == "sim" { "-simulator" } else { "" })
}

/// The C compiler for an iOS target: Xcode's clang (`xcrun --sdk SDK --find clang`) with the
/// target and the SDK's folder (`xcrun --sdk SDK --show-sdk-path`).
pub fn ios_cc(t: &Target, clang: &str, sdk_path: &str) -> Cc {
    let args = vec!["-target".into(), ios_clang_target(t), "-isysroot".into(), sdk_path.into()];
    Cc { program: clang.into(), args, os: "ios", target: Some(t.triple.clone()) }
}

/// What the linker is given for every program of a system, after its own files: on iOS, which
/// lets a program load no library by name, the SDK's zlib and SQLite, which the runtime then
/// finds among the program's own (runtime_std.h, `UNI_IOS`).
pub fn system_libraries(os: &str) -> &'static [&'static str] {
    if os == "ios" {
        &["-lz", "-lsqlite3"]
    } else {
        &[]
    }
}

/// Asks Xcode's `xcrun` for a path of an iOS SDK: `xcrun --sdk SDK ASK...`.
fn xcrun(sdk: &str, ask: &[&str]) -> Result<String, String> {
    let out = Command::new("xcrun").args(["--sdk", sdk]).args(ask).output();
    let out = out.map_err(|_| {
        "building for iOS needs Xcode, and `xcrun` was not found: iOS programs are built on a Mac with Xcode installed (from the App Store), chosen with `sudo xcode-select -s /Applications/Xcode.app`".to_string()
    })?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        let why = String::from_utf8_lossy(&out.stderr).lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("it failed").to_string();
        return Err(format!(
            "building for iOS needs Xcode's {} SDK, which `xcrun` did not find ({}): install Xcode (the Command Line Tools alone have no iOS SDK) and choose it with `sudo xcode-select -s /Applications/Xcode.app`",
            sdk, why
        ));
    }
    Ok(text)
}

/// The Android version of an API level, for messages.
pub fn android_version(api: u32) -> &'static str {
    match api {
        29 => "10",
        30 => "11",
        31 => "12",
        32 => "12L",
        33 => "13",
        34 => "14",
        35 => "15",
        _ => "16",
    }
}

/// Where the Android NDK is: `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT` or `ANDROID_NDK`, else the
/// newest NDK of the Android SDK (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, or Android Studio's own
/// folder), as Android's tools look for it. GitHub's runners set `ANDROID_NDK_HOME`.
pub fn android_ndk(env: impl Fn(&str) -> Option<String>, home: Option<std::path::PathBuf>) -> Result<std::path::PathBuf, String> {
    use std::path::PathBuf;
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK", "ANDROID_NDK_LATEST_HOME"] {
        if let Some(dir) = env(var).filter(|d| !d.is_empty()) {
            let dir = PathBuf::from(dir);
            if dir.join("toolchains").join("llvm").is_dir() {
                return Ok(dir);
            }
            return Err(format!("{} is {}, which is not an Android NDK (it has no toolchains/llvm)", var, dir.display()));
        }
    }
    let mut sdks: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(|v| env(v)).filter(|d| !d.is_empty()).map(PathBuf::from).collect();
    if let Some(h) = &home {
        sdks.push(h.join("Library/Android/sdk"));
        sdks.push(h.join("Android/Sdk"));
    }
    for sdk in sdks {
        let Ok(rd) = std::fs::read_dir(sdk.join("ndk")) else { continue };
        let mut found: Vec<(Vec<u32>, PathBuf)> = rd
            .flatten()
            .filter(|e| e.path().join("toolchains").join("llvm").is_dir())
            .map(|e| (e.file_name().to_string_lossy().split('.').map(|p| p.parse().unwrap_or(0)).collect(), e.path()))
            .collect();
        found.sort();
        if let Some((_, dir)) = found.pop() {
            return Ok(dir);
        }
    }
    Err("no Android NDK was found: install it with Android Studio's SDK Manager (SDK Tools, NDK), or download it from developer.android.com/ndk and set ANDROID_NDK_HOME to its folder".into())
}

/// The NDK's clang, which builds for every Android processor and API level with `--target`.
fn ndk_clang(ndk: &Path) -> Result<std::path::PathBuf, String> {
    let prebuilt = ndk.join("toolchains").join("llvm").join("prebuilt");
    // The NDK has one build for each system; Apple's runs on both of its processors.
    let host = match host_os() {
        "macos" => "darwin-x86_64",
        "linux" => "linux-x86_64",
        other => return Err(format!("the Android NDK's tools do not run on {}", other)),
    };
    let clang = prebuilt.join(host).join("bin").join("clang");
    if clang.is_file() {
        Ok(clang)
    } else {
        Err(format!("the Android NDK at {} has no clang for this machine ({} is missing)", ndk.display(), clang.display()))
    }
}

/// Chooses the C compiler for `--sanitize`, `--static` and `--target`, checks it can build a
/// program, and fills in `opts.cc`. Without those flags the usual compiler is kept.
pub fn resolve(opts: &mut BuildOptions) -> Result<(), String> {
    if !opts.sanitize.is_empty() && opts.target.is_some() {
        return Err("`--sanitize` builds a program to run on this machine, so it cannot be combined with `--target`".into());
    }
    if !opts.sanitize.is_empty() && opts.static_link {
        return Err("sanitizers need their runtime libraries linked dynamically, so `--sanitize` cannot be combined with `--static`".into());
    }
    if opts.profile && opts.strip {
        return Err("`--strip` removes the symbols `--profile` keeps; use one or the other".into());
    }
    let target = match &opts.target {
        Some(t) => Some(parse_target(t)?),
        None => None,
    };
    // A musl target is a static one, as Rust and zig make it.
    if target.as_ref().is_some_and(|t| t.abi == "musl") {
        opts.static_link = true;
    }
    let os = target.as_ref().map(|t| t.os).unwrap_or_else(host_os);
    if opts.static_link && matches!(os, "macos" | "ios") {
        let name = if os == "ios" { "iOS" } else { "macOS" };
        return Err(format!("{} has no fully static executables: Apple supports only programs linked against its system library. Build without `--static`", name));
    }
    if !opts.sanitize.is_empty() {
        opts.cc = Some(sanitizer_cc(&opts.sanitize)?);
        return Ok(());
    }
    // `--target` naming this machine changes nothing, except that a static build is then
    // linked against the C library the triple names.
    let named = target.is_some();
    let cc = match target.filter(|t| !t.is_host()) {
        Some(t) => cross_cc(&t)?,
        None if opts.static_link => static_cc(!named)?,
        None => return Ok(()),
    };
    let mut flags = vec![];
    if opts.static_link {
        flags.push("-static".to_string());
    }
    if let Err(why) = probe(&cc, &flags, false) {
        let what = match &cc.target {
            Some(t) => format!("the C compiler for {} (`{}`)", t, cc.shown()),
            None => format!("the C compiler `{}`", cc.shown()),
        };
        let link = if opts.static_link { " static" } else { "" };
        return Err(format!("{} cannot build a{} program: {}", what, link, why));
    }
    opts.cc = Some(cc);
    Ok(())
}

/// The first C compiler that can build and run a program with these sanitizers.
fn sanitizer_cc(sanitize: &[String]) -> Result<Cc, String> {
    let flags = vec![format!("-fsanitize={}", sanitize.join(","))];
    let mut tried: Vec<String> = vec![];
    if let Ok(cc) = std::env::var("UNI_CC") {
        tried.push(cc);
    } else {
        for cc in ["clang", "gcc", "cc"] {
            if cache::find_in_path(cc).is_some() {
                tried.push(cc.to_string());
            }
        }
    }
    let mut reasons = vec![];
    for program in &tried {
        let cc = Cc { program: program.clone(), args: vec![], os: host_os(), target: None };
        match probe(&cc, &flags, true) {
            Ok(()) => return Ok(cc),
            Err(why) => reasons.push(format!("  {}: {}", program, why)),
        }
    }
    if tried.is_empty() {
        return Err("no C compiler found: install clang or gcc, or set UNI_CC".into());
    }
    let mut hint = "Install the sanitizer runtime for one of them".to_string();
    if let Some(v) = reasons.iter().find_map(|r| llvm_version(r)) {
        hint.push_str(&format!(" (for clang on Debian and Ubuntu, the `libclang-rt-{}-dev` package)", v));
    }
    hint.push_str(", or set UNI_CC to a C compiler that has it.");
    Err(format!("cannot build with `--sanitize={}`: no C compiler here can.\n{}\n{}", sanitize.join(","), reasons.join("\n"), hint))
}

/// The LLVM version in a path such as `/usr/lib/llvm-18/lib/clang/18/...`.
fn llvm_version(text: &str) -> Option<String> {
    let at = text.find("/llvm-")? + 6;
    let v: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    Some(v).filter(|v| !v.is_empty())
}

/// A C compiler for a static executable on this machine: with `musl`, musl when it is
/// installed; glibc otherwise.
fn static_cc(musl: bool) -> Result<Cc, String> {
    let os = host_os();
    if let Ok(cc) = std::env::var("UNI_CC") {
        return Ok(Cc { program: cc, args: vec![], os, target: None });
    }
    if !musl {
        return Ok(Cc { program: crate::c_compiler(), args: vec![], os, target: None });
    }
    if cache::find_in_path("musl-gcc").is_some() {
        return Ok(Cc { program: "musl-gcc".into(), args: vec![], os, target: None });
    }
    if cache::find_in_path("zig").is_some() {
        let t = format!("{}-linux-musl", std::env::consts::ARCH);
        return Ok(Cc { program: "zig".into(), args: vec!["cc".into(), "-target".into(), t], os, target: None });
    }
    ui::warning(
        "no musl C compiler (musl-gcc or zig) was found, so the program is linked statically against glibc. \
         Such an executable still needs the system's glibc to look up host names, and may not run on another \
         Linux. Install musl (the musl-tools package on Debian and Ubuntu) for a fully static one.",
    );
    Ok(Cc { program: crate::c_compiler(), args: vec![], os, target: None })
}

/// A C compiler for another machine: `UNI_CC`, zig, clang with `UNI_SYSROOT`, musl-gcc for
/// musl on this machine's processor, or a cross gcc named after the triple.
fn cross_cc(t: &Target) -> Result<Cc, String> {
    let make = |program: &str, args: Vec<String>| Cc { program: program.into(), args, os: t.os, target: Some(t.triple.clone()) };
    if let Ok(cc) = std::env::var("UNI_CC") {
        return Ok(make(&cc, vec![]));
    }
    // Android's C library and headers come with its NDK, whose clang takes the API level in
    // the triple.
    if t.os == "android" {
        let ndk = android_ndk(|v| std::env::var(v).ok(), std::env::var_os("HOME").map(std::path::PathBuf::from))?;
        let clang = ndk_clang(&ndk)?;
        return Ok(make(&clang.to_string_lossy(), vec![format!("--target={}", t.triple)]));
    }
    // iOS's headers and libraries come with Xcode's SDK for it, a device's or the simulator's.
    if t.os == "ios" {
        let sdk = ios_sdk(t);
        return Ok(ios_cc(t, &xcrun(sdk, &["--find", "clang"])?, &xcrun(sdk, &["--show-sdk-path"])?));
    }
    if cache::find_in_path("zig").is_some() {
        return Ok(make("zig", vec!["cc".into(), "-target".into(), t.zig()]));
    }
    if let Some(root) = std::env::var("UNI_SYSROOT").ok().filter(|s| !s.is_empty()) {
        if cache::find_in_path("clang").is_some() {
            let mut args = vec![format!("--target={}", t.triple), format!("--sysroot={}", root)];
            if t.os == "linux" && cache::find_in_path("ld.lld").is_some() {
                args.push("-fuse-ld=lld".into());
            }
            return Ok(make("clang", args));
        }
    }
    let host_linux = host_os() == "linux";
    if t.os == "linux" && t.abi == "musl" && host_linux && t.arch == std::env::consts::ARCH && cache::find_in_path("musl-gcc").is_some() {
        return Ok(make("musl-gcc", vec![]));
    }
    let mut names = vec![format!("{}-gcc", t.triple)];
    if t.os == "linux" {
        names.push(format!("{}-linux-{}-gcc", t.arch, t.abi));
    }
    if let Some(n) = names.iter().find(|n| cache::find_in_path(n).is_some()) {
        return Ok(make(n, vec![]));
    }
    let mut ways = vec!["install zig, which brings the C libraries of every target".to_string()];
    if t.os == "linux" {
        let pkg = if t.abi == "gnu" { format!(" (the gcc-{}-linux-gnu package on Debian and Ubuntu)", t.arch.replace('_', "-")) } else { String::new() };
        ways.push(format!("install a cross compiler named `{}`{}", names.last().unwrap(), pkg));
    }
    ways.push("set UNI_SYSROOT to the target's system root for clang".into());
    ways.push("set UNI_CC to a C compiler for it".into());
    Err(format!("no C compiler for {} was found: {}", t.triple, ways.join(", or ")))
}

/// Builds a small program with a compiler and flags, and with `run` runs it too. A success
/// is remembered in the build cache.
fn probe(cc: &Cc, flags: &[String], run: bool) -> Result<(), String> {
    let key = cache::hash(&["uni-probe-1", &cache::tool_identity(&cc.program), &cc.args.join(" "), &flags.join(" "), if run { "run" } else { "" }]);
    let marker = cache::dir().join("probes").join(&key);
    if cache::enabled() && marker.is_file() {
        return Ok(());
    }
    let dir = crate::scratch_dir();
    let result = probe_in(&dir, cc, flags, run);
    let _ = std::fs::remove_dir_all(&dir);
    if result.is_ok() && cache::enabled() && std::fs::create_dir_all(marker.parent().unwrap()).is_ok() {
        let _ = std::fs::write(&marker, "ok\n");
    }
    result
}

fn probe_in(dir: &Path, cc: &Cc, flags: &[String], run: bool) -> Result<(), String> {
    let c = dir.join("probe.c");
    let exe = dir.join("probe");
    let text = "#include <stdio.h>\n#include <stdlib.h>\n#include <math.h>\n#include <pthread.h>\n\
                int main(int argc, char **argv) { (void)argv; char *p = malloc(8); p[0] = (char)argc; int r = p[0] - 1; free(p); \
                return r + (int)floor(0.5); }\n";
    std::fs::write(&c, text).map_err(|e| format!("cannot write {}: {}", c.display(), e))?;
    let out = Command::new(&cc.program).args(&cc.args).args(flags).arg("-pthread").arg(&c).arg("-o").arg(&exe).arg("-lm").output();
    let out = out.map_err(|e| format!("cannot run `{}`: {}", cc.program, e))?;
    if !out.status.success() {
        return Err(reason(&String::from_utf8_lossy(&out.stderr)));
    }
    if run {
        let ran = Command::new(&exe).output().map_err(|e| format!("cannot run what it built: {}", e))?;
        if !ran.status.success() {
            let text = String::from_utf8_lossy(&ran.stderr);
            let first = text.lines().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with("==")).unwrap_or("it failed");
            return Err(format!("what it built does not run here: {}", first));
        }
    }
    Ok(())
}

/// The useful part of a C compiler's complaint: the library or file it could not find, or its
/// first error.
fn reason(stderr: &str) -> String {
    for line in stderr.lines() {
        if let Some(at) = line.find("cannot find ") {
            let what = line[at + 12..].split(':').next().unwrap_or("").trim();
            let name = what.strip_prefix("-l").map(|l| format!("lib{}", l)).unwrap_or_else(|| what.to_string());
            if !name.is_empty() {
                return format!("{} is missing", name);
            }
        }
        if line.contains("fatal error:") || line.contains("error:") {
            return line.trim().to_string();
        }
    }
    stderr.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("it failed").to_string()
}

/// Options for the sanitizers' runtimes, for programs `uni run` and `uni test` start: stop at
/// the first error, which makes UBSan's reports failures. Options already in the environment
/// come after these, so they win.
pub fn set_sanitizer_env(sanitize: &[String]) {
    let set = |name: &str, ours: &str| {
        let value = match std::env::var(name) {
            Ok(theirs) if !theirs.is_empty() => format!("{}:{}", ours, theirs),
            _ => ours.to_string(),
        };
        std::env::set_var(name, value);
    };
    let has = |s: &str| sanitize.iter().any(|x| x == s);
    if has("address") {
        // LeakSanitizer is part of AddressSanitizer on Linux; macOS has no leak checker.
        let leaks = if host_os() == "linux" { "detect_leaks=1:" } else { "" };
        set("ASAN_OPTIONS", &format!("{}halt_on_error=1:detect_stack_use_after_return=1", leaks));
    }
    if has("undefined") {
        set("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1");
    }
    if has("thread") {
        set("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1");
    }
    if has("leak") || has("address") {
        set("LSAN_OPTIONS", "print_suppressions=0");
    }
}

/// Library names the runtime loads with `dlopen`, by the standard library module that needs
/// them: a static executable cannot load them.
pub fn dlopen_needs(modules: &[String]) -> Vec<&'static str> {
    let mut out = vec![];
    let uses = |names: &[&str]| modules.iter().any(|m| names.contains(&m.as_str()));
    if uses(&["net", "http", "postgres", "mysql", "redis", "mongodb"]) {
        out.push("TLS (OpenSSL)");
    }
    if uses(&["compress", "http"]) {
        out.push("compression (zlib)");
    }
    if uses(&["sqlite"]) {
        out.push("SQLite (libsqlite3)");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_targets() {
        let t = parse_target("aarch64-linux-android").unwrap();
        assert_eq!((t.triple.as_str(), t.arch.as_str(), t.os, t.api), ("aarch64-linux-android29", "aarch64", "android", 29));
        assert_eq!(parse_target("android").unwrap().triple, "aarch64-linux-android29");
        assert_eq!(parse_target("x86_64-linux-android30").unwrap().triple, "x86_64-linux-android30");
        assert_eq!(parse_target("aarch64-unknown-linux-android33").unwrap().api, 33);
        assert!(parse_target("aarch64-linux-android28").unwrap_err().contains("Android 10 (API level 29) and later"));
        assert!(parse_target("riscv64-linux-android").unwrap_err().contains("Android runs on aarch64 and x86_64"));
        assert!(parse_target("aarch64-linux-androidx").unwrap_err().contains("ends in `android` and an API level"));
        assert!(!parse_target("x86_64-linux-android").unwrap().is_host());
    }

    #[test]
    fn ios_targets() {
        let t = parse_target("aarch64-apple-ios").unwrap();
        assert_eq!((t.triple.as_str(), t.arch.as_str(), t.os, t.abi.as_str()), ("aarch64-apple-ios", "aarch64", "ios", ""));
        assert_eq!(parse_target("arm64-apple-ios").unwrap().triple, "aarch64-apple-ios");
        assert_eq!(parse_target("ios").unwrap().triple, "aarch64-apple-ios");
        let sim = parse_target("aarch64-apple-ios-sim").unwrap();
        assert_eq!((sim.triple.as_str(), sim.os, sim.abi.as_str()), ("aarch64-apple-ios-sim", "ios", "sim"));
        assert_eq!(parse_target("arm64-apple-ios-simulator").unwrap().triple, "aarch64-apple-ios-sim");
        assert_eq!(parse_target("x86_64-apple-ios-sim").unwrap().triple, "x86_64-apple-ios-sim");
        assert!(!t.is_host() && !sim.is_host());
        assert_eq!(parse_target("arm64-apple-darwin").unwrap().os, "macos");
        let refused = |triple: &str, want: &str| {
            let e = parse_target(triple).unwrap_err();
            assert!(e.contains(want), "{}: {}", triple, e);
        };
        refused("x86_64-apple-ios", "an iPhone with an Intel processor");
        refused("riscv64-apple-ios", "iOS runs on aarch64 (arm64)");
        refused("aarch64-apple-ios16.0", "names a version of iOS; Uni builds for iOS 16 and later");
        refused("arm64-apple-ios17.0-simulator", "names a version of iOS");
        refused("aarch64-apple-ios-macabi", "Mac Catalyst apps are not supported");
        refused("aarch64-apple-ios-sim-x", "one for iOS is aarch64-apple-ios, aarch64-apple-ios-sim or x86_64-apple-ios-sim");
        for other in ["aarch64-apple-tvos", "aarch64-apple-watchos", "arm64-apple-visionos", "aarch64-apple-xros-sim"] {
            refused(other, "builds for macOS and iOS (aarch64-apple-darwin, aarch64-apple-ios), not tvOS, watchOS or visionOS");
        }
    }

    #[test]
    fn ios_compilers() {
        let device = parse_target("aarch64-apple-ios").unwrap();
        assert_eq!(ios_sdk(&device), "iphoneos");
        let cc = ios_cc(&device, "/Xcode/usr/bin/clang", "/Xcode/SDKs/iPhoneOS.sdk");
        assert_eq!(cc.shown(), "/Xcode/usr/bin/clang -target arm64-apple-ios16.0 -isysroot /Xcode/SDKs/iPhoneOS.sdk");
        assert_eq!((cc.os, cc.target.as_deref()), ("ios", Some("aarch64-apple-ios")));
        let sim = parse_target("aarch64-apple-ios-sim").unwrap();
        assert_eq!(ios_sdk(&sim), "iphonesimulator");
        assert_eq!(ios_cc(&sim, "clang", "/sim.sdk").shown(), "clang -target arm64-apple-ios16.0-simulator -isysroot /sim.sdk");
        let intel = parse_target("x86_64-apple-ios-sim").unwrap();
        assert_eq!((ios_sdk(&intel), ios_clang_target(&intel).as_str()), ("iphonesimulator", "x86_64-apple-ios16.0-simulator"));
        assert_eq!(system_libraries("ios"), ["-lz", "-lsqlite3"]);
        assert!(system_libraries("macos").is_empty() && system_libraries("linux").is_empty());
        // Without Xcode the build says it needs it.
        if cache::find_in_path("xcrun").is_none() && std::env::var_os("UNI_CC").is_none() {
            let e = cross_cc(&sim).unwrap_err();
            assert!(e.contains("building for iOS needs Xcode, and `xcrun` was not found"), "{}", e);
        }
    }

    #[test]
    fn finding_the_ndk() {
        let dir = std::env::temp_dir().join(format!("uni-ndk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for v in ["27.2.12479018", "29.0.14206865", "9.1.0"] {
            std::fs::create_dir_all(dir.join("sdk/ndk").join(v).join("toolchains/llvm")).unwrap();
        }
        std::fs::create_dir_all(dir.join("sdk/ndk/30.0.1")).unwrap();
        let env = |pairs: Vec<(&'static str, String)>| move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.clone());
        let path = |p: &str| dir.join(p).to_string_lossy().to_string();
        // The newest of the SDK's, by version, not by name; one without its tools is skipped.
        assert_eq!(android_ndk(env(vec![("ANDROID_HOME", path("sdk"))]), None).unwrap(), dir.join("sdk/ndk/29.0.14206865"));
        // Android Studio's folder, from the home folder.
        std::fs::create_dir_all(dir.join("home/Android")).unwrap();
        std::fs::rename(dir.join("sdk"), dir.join("home/Android/Sdk")).unwrap();
        assert_eq!(android_ndk(env(vec![]), Some(dir.join("home"))).unwrap(), dir.join("home/Android/Sdk/ndk/29.0.14206865"));
        // ANDROID_NDK_HOME wins, and must be an NDK.
        let older = env(vec![("ANDROID_NDK_HOME", path("home/Android/Sdk/ndk/27.2.12479018"))]);
        assert_eq!(android_ndk(older, Some(dir.join("home"))).unwrap(), dir.join("home/Android/Sdk/ndk/27.2.12479018"));
        assert!(android_ndk(env(vec![("ANDROID_NDK_HOME", "/nonexistent".into())]), None).unwrap_err().contains("is not an Android NDK"));
        assert!(android_ndk(env(vec![]), None).unwrap_err().contains("no Android NDK was found"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
