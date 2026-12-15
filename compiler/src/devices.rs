//! `uni run --ios` and `uni run --android` (`uni run:ios`, `uni dev:android`, …): a program
//! run as an app on a phone, a simulator or an emulator, found without being named.
//!
//! The devices are asked of the platforms' own tools: `xcrun simctl` for iOS's simulators,
//! `xcrun devicectl` for iPhones and iPads, `adb` for Android phones and running emulators and
//! `emulator -list-avds` for the emulators that are not. One running device is used; with several,
//! a person at a terminal is asked which; with none, a simulator or emulator is started. The
//! program is built into an app for that device (`uni build --app`'s bundle or APK, signed for a
//! phone by `provision.rs`), installed and opened, and what it prints is shown here until it
//! ends. With `--watch` it is built, installed and opened again whenever a file changes.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::ui;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Platform {
    Ios,
    Android,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Platform::Ios => "iOS",
            Platform::Android => "Android",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// An iPhone or iPad, or an Android phone or tablet.
    Phone,
    Simulator,
    Emulator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub platform: Platform,
    pub kind: Kind,
    /// A simulator's or a phone's UDID, an Android device's serial, or an emulator's AVD name
    /// while it is not running.
    pub id: String,
    pub name: String,
    /// As `iOS 26.5` or `Android 15`; empty when not known.
    pub os: String,
    /// A booted simulator, a connected phone, a running emulator.
    pub running: bool,
    /// An Android device's processor, as `arm64-v8a`.
    pub abi: String,
    /// Why it cannot run apps yet, as a phone without Developer Mode.
    pub blocked: Option<String>,
}

impl Device {
    pub fn describe(&self) -> String {
        let kind = match self.kind {
            Kind::Phone => "",
            Kind::Simulator => " simulator",
            Kind::Emulator => " emulator",
        };
        if self.os.is_empty() {
            format!("{}{}", self.name, kind)
        } else {
            format!("{} ({}{})", self.name, self.os, kind)
        }
    }
}

// ---------------------------------------------------------------- finding devices

/// The simulators `xcrun simctl list devices available -j` lists, iOS's only.
pub fn parse_simctl(text: &str) -> Vec<Device> {
    let Some(json) = crate::json::parse(text) else { return vec![] };
    let Json::Obj(runtimes) = json.get("devices") else { return vec![] };
    let mut out = vec![];
    // Newest runtime first: `com.apple.CoreSimulator.SimRuntime.iOS-26-5`.
    let mut runtimes: Vec<(Vec<u32>, &Json)> = runtimes
        .iter()
        .filter_map(|(k, v)| {
            let version = k.rsplit('.').next()?.strip_prefix("iOS-")?;
            Some((version.split('-').filter_map(|p| p.parse().ok()).collect(), v))
        })
        .collect();
    runtimes.sort_by(|a, b| b.0.cmp(&a.0));
    for (version, devices) in runtimes {
        let os = format!("iOS {}", version.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("."));
        for d in devices.items() {
            if d.get("isAvailable") == &Json::Bool(false) {
                continue;
            }
            let (Some(udid), Some(name)) = (d.get("udid").str(), d.get("name").str()) else { continue };
            out.push(Device { platform: Platform::Ios, kind: Kind::Simulator, id: udid.into(), name: name.into(), os: os.clone(), running: d.get("state").str() == Some("Booted"), abi: String::new(), blocked: None });
        }
    }
    out
}

/// The iPhones and iPads `xcrun devicectl list devices --json-output -` lists: its `properties`
/// as Xcode 26 gives them, or the fields before them.
pub fn parse_devicectl(text: &str) -> Vec<Device> {
    let Some(json) = crate::json::parse(text) else { return vec![] };
    let mut out = vec![];
    for d in json.get("result").get("devices").items() {
        let p = d.get("properties");
        let pick = |new: &Json, old: &Json| -> Option<String> { new.str().or(old.str()).map(|s| s.to_string()) };
        let hw = (p.get("hardware"), d.get("hardwareProperties"));
        if pick(hw.0.get("reality"), hw.1.get("reality")).as_deref() != Some("physical") || pick(hw.0.get("platform"), hw.1.get("platform")).as_deref() != Some("iOS") {
            continue;
        }
        let Some(udid) = pick(hw.0.get("udid"), hw.1.get("udid")) else { continue };
        let name = pick(p.get("state").get("name"), d.get("deviceProperties").get("name")).unwrap_or_else(|| "iPhone".into());
        let state = pick(p.get("connection").get("state"), d.get("connectionProperties").get("tunnelState")).unwrap_or_default();
        if state == "unavailable" || state.is_empty() {
            continue;
        }
        let os = pick(p.get("software").get("osVersionNumber").get("stringValue"), d.get("deviceProperties").get("osVersionNumber")).map(|v| format!("iOS {}", v)).unwrap_or_default();
        let dev_mode = p.get("state").get("developerModeStatus");
        let disabled = match dev_mode {
            Json::Obj(items) => items.iter().any(|(k, _)| k == "disabled"),
            _ => d.get("deviceProperties").get("developerModeStatus").str() == Some("disabled"),
        };
        let paired = pick(p.get("connection").get("pairingState"), d.get("connectionProperties").get("pairingState")).as_deref() == Some("paired");
        let blocked = if !paired {
            Some("it is not paired with this Mac: unlock it and choose Trust".to_string())
        } else if disabled {
            Some("Developer Mode is off: turn it on in its Settings, Privacy & Security, Developer Mode".to_string())
        } else {
            None
        };
        // A phone on a cable or this network whose tunnel is down is still there: devicectl
        // brings the tunnel up when it installs.
        let transport = pick(p.get("connection").get("transportType"), d.get("connectionProperties").get("transportType")).unwrap_or_default();
        let reachable = state == "connected" || matches!(transport.as_str(), "wired" | "localNetwork");
        out.push(Device { platform: Platform::Ios, kind: Kind::Phone, id: udid, name, os, running: reachable, abi: "arm64".into(), blocked });
    }
    out
}

/// `adb devices -l`: each device's serial, state and model.
pub fn parse_adb_devices(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let serial = parts.next()?.to_string();
            let state = parts.next()?.to_string();
            let model = parts.find_map(|p| p.strip_prefix("model:")).map(|m| m.replace('_', " ")).unwrap_or_default();
            Some((serial, state, model))
        })
        .collect()
}

/// The Android SDK's folder, as Android's tools find it.
fn android_sdk() -> Option<PathBuf> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    [env("ANDROID_HOME"), env("ANDROID_SDK_ROOT"), Some(home.join("Library/Android/sdk")), Some(home.join("Android/Sdk"))].into_iter().flatten().find(|p| p.is_dir())
}

fn sdk_tool(sub: &str, name: &str) -> Option<PathBuf> {
    android_sdk().map(|s| s.join(sub).join(name)).filter(|p| p.is_file()).or_else(|| crate::cache::find_in_path(name))
}

fn adb() -> Option<PathBuf> {
    sdk_tool("platform-tools", "adb")
}

fn emulator() -> Option<PathBuf> {
    sdk_tool("emulator", "emulator")
}

/// A tool's standard output, when it ran and succeeded.
fn output(cmd: &mut Command) -> Option<String> {
    let o = cmd.stderr(Stdio::null()).output().ok()?;
    if o.status.success() {
        Some(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        None
    }
}

fn ios_devices() -> Vec<Device> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let mut out = vec![];
    if let Some(text) = output(Command::new("xcrun").args(["devicectl", "list", "devices", "--json-output", "-", "-q"])) {
        out.extend(parse_devicectl(&text));
    }
    if let Some(text) = output(Command::new("xcrun").args(["simctl", "list", "devices", "available", "-j"])) {
        out.extend(parse_simctl(&text));
    }
    out
}

/// An Android device's name, version and processor.
fn android_device(adb: &Path, serial: &str, model: &str) -> Device {
    let props = output(Command::new(adb).args(["-s", serial, "shell", "getprop ro.build.version.release; getprop ro.product.cpu.abi"])).unwrap_or_default();
    let mut lines = props.lines().map(|l| l.trim().to_string());
    let version = lines.next().unwrap_or_default();
    let abi = lines.next().unwrap_or_default();
    let emulator = serial.starts_with("emulator-");
    let name = if emulator {
        // `emu avd name` answers the AVD's name, then `OK`.
        output(Command::new(adb).args(["-s", serial, "emu", "avd", "name"])).and_then(|t| t.lines().next().map(|l| l.trim().to_string())).filter(|n| !n.is_empty() && n != "OK").unwrap_or_else(|| model.to_string())
    } else {
        model.to_string()
    };
    Device { platform: Platform::Android, kind: if emulator { Kind::Emulator } else { Kind::Phone }, id: serial.into(), name: if name.is_empty() { serial.into() } else { name }, os: if version.is_empty() { String::new() } else { format!("Android {}", version) }, running: true, abi, blocked: None }
}

fn android_devices() -> Vec<Device> {
    let mut out = vec![];
    if let Some(adb) = adb() {
        let text = output(Command::new(&adb).args(["devices", "-l"])).unwrap_or_default();
        for (serial, state, model) in parse_adb_devices(&text) {
            match state.as_str() {
                "device" => out.push(android_device(&adb, &serial, &model)),
                "unauthorized" => out.push(Device { platform: Platform::Android, kind: Kind::Phone, id: serial.clone(), name: if model.is_empty() { serial } else { model }, os: String::new(), running: true, abi: String::new(), blocked: Some("it has not allowed USB debugging from this computer: unlock it and choose Allow".into()) }),
                _ => {}
            }
        }
    }
    if let Some(emu) = emulator() {
        for avd in output(Command::new(emu).arg("-list-avds")).unwrap_or_default().lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("INFO")) {
            if !out.iter().any(|d| d.kind == Kind::Emulator && d.name == avd) {
                out.push(Device { platform: Platform::Android, kind: Kind::Emulator, id: avd.into(), name: avd.into(), os: String::new(), running: false, abi: String::new(), blocked: None });
            }
        }
    }
    out
}

/// Every device of the platforms asked for: phones first, then running simulators and
/// emulators, then the rest.
pub fn list(platforms: &[Platform]) -> Vec<Device> {
    let mut out = vec![];
    if platforms.contains(&Platform::Ios) {
        out.extend(ios_devices());
    }
    if platforms.contains(&Platform::Android) {
        out.extend(android_devices());
    }
    out.sort_by_key(|d| (!d.running, d.kind != Kind::Phone));
    out
}

// ---------------------------------------------------------------- choosing one

/// The device to run on: the one `wanted` names (an id, or a name, whole or in part), or else
/// the one running, or else one to start. With several running, `ask` chooses (a person at a
/// terminal), or the first is taken.
pub fn choose(devices: &[Device], platform: Option<Platform>, wanted: Option<&str>, ask: &dyn Fn(&[Device]) -> Option<usize>) -> Result<Device, String> {
    let all: Vec<&Device> = devices.iter().filter(|d| platform.is_none_or(|p| d.platform == p)).collect();
    let what = platform.map(|p| p.name()).unwrap_or("iOS or Android");
    if let Some(w) = wanted {
        let lower = w.to_lowercase();
        let exact: Vec<&Device> = all.iter().copied().filter(|d| d.id.eq_ignore_ascii_case(w) || d.name.to_lowercase() == lower).collect();
        let found: Vec<&Device> = if exact.is_empty() { all.iter().copied().filter(|d| d.name.to_lowercase().contains(&lower)).collect() } else { exact };
        // Of several with one name (a simulator on two runtimes), a running one, else the newest.
        return match found.iter().find(|d| d.running).or(found.first()) {
            Some(d) if found.iter().all(|f| f.name == d.name) => Ok((*d).clone()),
            Some(_) => {
                if let Some(i) = ask(&found.iter().map(|d| (*d).clone()).collect::<Vec<_>>()) {
                    return Ok(found[i].clone());
                }
                let names: Vec<String> = found.iter().map(|d| format!("{} [{}]", d.describe(), d.id)).collect();
                Err(format!("`{}` names {} devices: {}; give a whole name or an id", w, found.len(), names.join(", ")))
            }
            None => Err(format!("no {} device is called `{}`; `uni devices` lists them", what, w)),
        };
    }
    let running: Vec<Device> = all.iter().filter(|d| d.running).map(|d| (*d).clone()).collect();
    match running.len() {
        1 => return Ok(running[0].clone()),
        0 => {}
        _ => return Ok(ask(&running).map(|i| running[i].clone()).unwrap_or_else(|| running[0].clone())),
    }
    // Nothing is running: start the newest iPhone simulator, or the first emulator.
    let start = all.iter().find(|d| d.kind == Kind::Simulator && d.name.starts_with("iPhone")).or_else(|| all.iter().find(|d| d.kind != Kind::Phone));
    match start {
        Some(d) => Ok((*d).clone()),
        None => Err(match platform {
            Some(Platform::Ios) if !cfg!(target_os = "macos") => "running on iOS needs a Mac with Xcode".to_string(),
            Some(Platform::Ios) => "no iPhone is connected and no simulator is installed: connect one, or add a simulator in Xcode's Settings, Components".to_string(),
            Some(Platform::Android) if adb().is_none() => "no Android SDK was found (ANDROID_HOME, or Android Studio's): install Android Studio, which brings it".to_string(),
            Some(Platform::Android) => "no Android phone is connected and there is no emulator: connect a phone with USB debugging on, or make an emulator in Android Studio's Device Manager".to_string(),
            None => "no device was found: `uni devices` lists what there is".to_string(),
        }),
    }
}

/// A person's choice among devices, asked on the terminal; `None` without one.
pub fn ask_terminal(devices: &[Device]) -> Option<usize> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    let p = ui::Paint::of(ui::Stream::Err);
    eprintln!("{}", p.bold("Which device?"));
    for (i, d) in devices.iter().enumerate() {
        eprintln!("  {} {}", p.bold_cyan(&format!("{})", i + 1)), d.describe());
    }
    loop {
        eprint!("{} ", p.dim(&format!("1-{} [1]:", devices.len())));
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).ok()? == 0 {
            return None;
        }
        let t = line.trim();
        if t.is_empty() {
            return Some(0);
        }
        match t.parse::<usize>() {
            Ok(n) if (1..=devices.len()).contains(&n) => return Some(n - 1),
            _ => eprintln!("a number from 1 to {}", devices.len()),
        }
    }
}

/// Lists the devices: `uni devices`.
pub fn cmd_devices(args: &[String]) -> i32 {
    let platforms: Vec<Platform> = match args.first().map(|a| a.as_str()) {
        None => vec![Platform::Ios, Platform::Android],
        Some("--ios" | "ios") => vec![Platform::Ios],
        Some("--android" | "android") => vec![Platform::Android],
        Some(other) => {
            ui::error(&format!("`uni devices` takes `--ios` or `--android`, not `{}`", other));
            return 2;
        }
    };
    let devices = list(&platforms);
    if devices.is_empty() {
        println!("no devices: connect a phone, or install a simulator (Xcode) or an emulator (Android Studio)");
        return 0;
    }
    let p = ui::Paint::of(ui::Stream::Out);
    for d in &devices {
        let state = if let Some(b) = &d.blocked {
            p.bold_yellow(&format!("blocked: {}", b))
        } else if d.running {
            p.bold_green(if d.kind == Kind::Phone { "connected" } else { "running" })
        } else {
            p.dim(if d.kind == Kind::Phone { "not connected" } else { "off" })
        };
        println!("{:<8} {:<44} {:<40} {}", d.platform.name(), d.describe(), p.dim(&d.id), state);
    }
    0
}

// ---------------------------------------------------------------- starting, installing, opening

/// Starts a simulator or emulator that is not running, and waits until it can take an app.
/// A simulator's window is brought forward either way, as running an app there shows it.
pub fn start(d: &mut Device) -> Result<(), String> {
    match (d.platform, d.kind) {
        (Platform::Ios, Kind::Simulator) => {
            if !d.running {
                let _spinner = ui::Spinner::start(&format!("Starting {}", d.describe()));
                let _ = Command::new("xcrun").args(["simctl", "boot", &d.id]).stdout(Stdio::null()).stderr(Stdio::null()).status();
                let ok = Command::new("xcrun").args(["simctl", "bootstatus", &d.id, "-b"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
                if !ok {
                    return Err(format!("the simulator {} did not start: `xcrun simctl boot {}` says why", d.describe(), d.id));
                }
                d.running = true;
                ui::done(&format!("Started {}", d.describe()));
            }
            let _ = Command::new("open").args(["-a", "Simulator", "--args", "-CurrentDeviceUDID", &d.id]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            Ok(())
        }
        (Platform::Android, Kind::Emulator) if !d.running => start_emulator(d),
        _ if !d.running => Err(format!("{} is not connected: connect it with a cable, and unlock it", d.describe())),
        _ => Ok(()),
    }
}

fn start_emulator(d: &mut Device) -> Result<(), String> {
    let (Some(emu), Some(adb)) = (emulator(), adb()) else {
        return Err("the Android SDK's emulator and adb were not found: install them with Android Studio's SDK Manager".into());
    };
    let avd = d.id.clone();
    let spinner = ui::Spinner::start(&format!("Starting the {} emulator", avd));
    let mut cmd = Command::new(emu);
    cmd.args(["-avd", &avd, "-netdelay", "none", "-netspeed", "full"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // In a process group of its own, so that ^C here does not close it: an emulator is slow to
    // start, and stays for the next run, as one started by Android Studio does.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the emulator: {}", e))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(240) {
        std::thread::sleep(Duration::from_millis(1000));
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("the emulator {} stopped as it started ({}): Android Studio's Device Manager can start it and say why", avd, status));
        }
        let text = output(Command::new(&adb).args(["devices", "-l"])).unwrap_or_default();
        for (serial, state, model) in parse_adb_devices(&text) {
            if state != "device" || !serial.starts_with("emulator-") {
                continue;
            }
            let found = android_device(&adb, &serial, &model);
            if found.name != avd {
                continue;
            }
            let booted = output(Command::new(&adb).args(["-s", &serial, "shell", "getprop", "sys.boot_completed"])).is_some_and(|t| t.trim() == "1");
            if booted {
                drop(spinner);
                *d = found;
                ui::done(&format!("Started {} in {}", d.describe(), ui::duration(started.elapsed())));
                return Ok(());
            }
        }
    }
    Err(format!("the emulator {} did not finish starting in four minutes", avd))
}

/// What to run: an app built for a device.
pub struct Built {
    /// The `.app` bundle or the `.apk`.
    pub path: PathBuf,
    /// Its bundle id or application id.
    pub id: String,
    /// Its name, the tag its output is logged under on Android.
    pub name: String,
}

fn quiet(cmd: &mut Command, what: &str) -> Result<(), String> {
    let o = cmd.output().map_err(|e| format!("cannot {}: {}", what, e))?;
    if o.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout));
    Err(format!("cannot {}: {}", what, text.trim()))
}

pub fn install(d: &Device, app: &Built) -> Result<(), String> {
    let started = Instant::now();
    let mut spinner = Some(ui::Spinner::start(&format!("Installing on {}", d.name)));
    let what = format!("install {} on {}", app.path.display(), d.describe());
    let result = match (d.platform, d.kind) {
        (Platform::Ios, Kind::Simulator) => quiet(Command::new("xcrun").args(["simctl", "install", &d.id]).arg(&app.path), &what),
        (Platform::Ios, _) => {
            // A phone on Wi-Fi drops the connection now and then; it is tried again.
            let install = || {
                let mut tries = 0;
                loop {
                    let r = quiet(Command::new("xcrun").args(["devicectl", "device", "install", "app", "-q", "--device", &d.id]).arg(&app.path), &what);
                    match r {
                        Err(e) if tries < 2 && (e.contains("Connection interrupted") || e.contains("unexpectedly closed")) => tries += 1,
                        r => return r,
                    }
                }
            };
            match install() {
                // The app there was signed by another team: as on Android, it is replaced, which
                // loses its data.
                Err(e) if e.contains("MismatchedApplicationIdentifierEntitlement") => {
                    spinner = None;
                    ui::warning(&format!("{} on {} was signed by another team, so it is uninstalled first, with its data", app.id, d.name));
                    let _ = Command::new("xcrun").args(["devicectl", "device", "uninstall", "app", "-q", "--device", &d.id, &app.id]).output();
                    install()
                }
                r => r,
            }
        }
        (Platform::Android, _) => {
            let adb = adb().ok_or("adb was not found: install Android Studio's platform tools")?;
            match quiet(Command::new(&adb).args(["-s", &d.id, "install", "-r"]).arg(&app.path), &what) {
                // The app there was signed with another key: as Android Studio does, it is
                // replaced, which loses its data.
                Err(e) if e.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") => {
                    spinner = None;
                    ui::warning(&format!("{} on {} was signed with another key, so it is uninstalled first, with its data", app.id, d.name));
                    let _ = Command::new(&adb).args(["-s", &d.id, "uninstall", &app.id]).output();
                    quiet(Command::new(&adb).args(["-s", &d.id, "install"]).arg(&app.path), &what)
                }
                r => r,
            }
        }
    };
    drop(spinner);
    result?;
    ui::done(&format!("Installed on {} in {}", d.describe(), ui::duration(started.elapsed())));
    Ok(())
}

/// A running app whose output is being shown.
pub struct Launched {
    child: Child,
    /// For Android: the thread that ends when the app's process does.
    watcher: Option<std::thread::JoinHandle<()>>,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Launched {
    /// Whether the app is still running.
    pub fn running(&mut self) -> bool {
        !self.done.load(std::sync::atomic::Ordering::Relaxed) && matches!(self.child.try_wait(), Ok(None))
    }

    /// Waits for the app to end; its status, where the platform says it.
    pub fn wait(mut self) -> i32 {
        let status = self.child.wait();
        if let Some(w) = self.watcher.take() {
            let _ = w.join();
        }
        match status {
            Ok(s) => s.code().unwrap_or(0),
            Err(_) => 1,
        }
    }

    /// Stops showing its output, and on iOS the app with it.
    pub fn stop(mut self) {
        self.done.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The lines the launching tools print about themselves rather than the app's.
fn tool_line(line: &str, id: &str) -> bool {
    line.starts_with("Launched application with ")
        || line.starts_with("Waiting for the application to terminate")
        || line.starts_with("App terminated due to signal")
        // logcat's banners, as `--------- beginning of main`.
        || line.starts_with("--------- beginning of ")
        // The simulator's runtime says this of its own frameworks in every app.
        || (line.starts_with("objc[") && line.contains("is implemented in both"))
        || launched_line(line, id)
}

/// Whether a tool's line says the app has opened: devicectl's `Launched application with …`,
/// simctl's `ID: PID`.
fn launched_line(line: &str, id: &str) -> bool {
    line.starts_with("Launched application with ") || (line.starts_with(id) && line[id.len()..].starts_with(": ") && line[id.len() + 2..].trim().chars().all(|c| c.is_ascii_digit()))
}

/// What a launching tool's `ERROR:` block means, in a line: the common reasons an app does not
/// open on a phone, with what to do; `None` for the others, which are shown as they came.
pub fn launch_error(text: &str, device: &str) -> Option<String> {
    if text.contains("could not be, unlocked") || text.contains("BSErrorCodeDescription = Locked") {
        Some(format!("{} is locked: unlock it, and run again", device))
    } else if text.contains("explicitly trusted") || text.contains("profile has not been") || text.contains("invalid code signature") {
        Some(format!("{} does not trust this developer yet: on it, open Settings, General, VPN & Device Management, choose your Apple Development certificate and Trust it, then run again", device))
    } else {
        None
    }
}

/// Copies a tool's output here, line by line, without the tool's own lines. `opened` is said
/// when the tool says the app has opened; an `ERROR:` block of the tool's is said in a line by
/// `launch_error` when it can be.
fn relay(from: impl std::io::Read + Send + 'static, id: String, err: bool, opened: Option<String>, device: String) {
    std::thread::spawn(move || {
        let mut error: Option<String> = None;
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            if let Some(e) = error.as_mut() {
                e.push_str(&line);
                e.push('\n');
                continue;
            }
            if line.starts_with("ERROR: ") {
                error = Some(format!("{}\n", line));
                continue;
            }
            if launched_line(&line, &id) {
                if let Some(m) = &opened {
                    ui::done(m);
                }
            }
            if tool_line(&line, &id) {
                continue;
            }
            if err {
                eprintln!("{}", line);
            } else {
                println!("{}", line);
            }
        }
        if let Some(e) = error {
            match launch_error(&e, &device) {
                Some(said) => ui::error(&said),
                None => eprint!("{}", e),
            }
        }
    });
}

/// Whether a phone is locked, which keeps an app from opening; `None` when it cannot be told.
fn phone_locked(udid: &str) -> Option<bool> {
    let text = output(Command::new("xcrun").args(["devicectl", "device", "info", "lockState", "--device", udid, "--json-output", "-", "-q"]))?;
    match crate::json::parse(&text)?.get("result").get("passcodeRequired") {
        Json::Bool(b) => Some(*b),
        _ => None,
    }
}

/// Opens the app, with `args`, and shows what it prints.
pub fn launch(d: &Device, app: &Built, args: &[String]) -> Result<Launched, String> {
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut cmd;
    match (d.platform, d.kind) {
        (Platform::Ios, Kind::Simulator) => {
            cmd = Command::new("xcrun");
            cmd.args(["simctl", "launch", "--console-pty", "--terminate-running-process", &d.id, &app.id]).args(args).env("SIMCTL_CHILD_UNI_LINE_OUTPUT", "1");
        }
        (Platform::Ios, _) => {
            // As Expo does, a locked phone is waited for rather than failed on.
            if phone_locked(&d.id) == Some(true) {
                let _spinner = ui::Spinner::start(&format!("Unlock {} to open {}", d.name, app.name));
                let started = Instant::now();
                while phone_locked(&d.id) == Some(true) {
                    if started.elapsed() > Duration::from_secs(300) {
                        return Err(format!("{} stayed locked for five minutes; unlock it, and run again", d.name));
                    }
                    std::thread::sleep(Duration::from_millis(700));
                }
            }
            cmd = Command::new("xcrun");
            cmd.args(["devicectl", "device", "process", "launch", "--device", &d.id, "--console", "--terminate-existing", &app.id]).args(args).env("DEVICECTL_CHILD_UNI_LINE_OUTPUT", "1");
        }
        (Platform::Android, _) => return launch_android(d, app, args, done),
    }
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cannot open {} on {}: {}", app.name, d.name, e))?;
    let opened = format!("Opened {} on {}", app.name, d.describe());
    relay(child.stdout.take().unwrap(), app.id.clone(), false, Some(opened.clone()), d.name.clone());
    relay(child.stderr.take().unwrap(), app.id.clone(), true, Some(opened), d.name.clone());
    Ok(Launched { child, watcher: None, done })
}

fn launch_android(d: &Device, app: &Built, args: &[String], done: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Launched, String> {
    let adb = adb().ok_or("adb was not found: install Android Studio's platform tools")?;
    if !args.is_empty() {
        ui::warning("an Android app is given the arguments of `args` under [app] in uni.toml, not those of the command line");
    }
    let activity = format!("{}/android.app.NativeActivity", app.id);
    quiet(Command::new(&adb).args(["-s", &d.id, "shell", "am", "start", "-S", "-W", "-n", &activity]), &format!("open {} on {}", app.name, d.name))?;
    // Its process, once Android has made it.
    let pid = |adb: &Path| output(Command::new(adb).args(["-s", &d.id, "shell", "pidof", &app.id])).map(|t| t.trim().to_string()).filter(|p| !p.is_empty());
    let started = Instant::now();
    let mut found = None;
    while started.elapsed() < Duration::from_secs(10) {
        if let Some(p) = pid(&adb) {
            found = Some(p);
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(process) = found else {
        return Err(format!("{} closed as it opened on {}: `adb -s {} logcat` shows why", app.name, d.name, d.id));
    };
    // The program's output is logged under its name, a line at a time, in its process.
    let tag = format!("{}:V", app.name);
    let mut child = Command::new(&adb)
        .args(["-s", &d.id, "logcat", "-v", "raw", &format!("--pid={}", process), "-s", &tag, "AndroidRuntime:E", "DEBUG:F"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot read the log of {}: {}", d.name, e))?;
    relay(child.stdout.take().unwrap(), app.id.clone(), false, None, d.name.clone());
    ui::done(&format!("Opened {} on {}", app.name, d.describe()));
    let logcat_id = child.id();
    let serial = d.id.clone();
    let id = app.id.clone();
    let flag = done.clone();
    // When the app's process ends, so does the log.
    let watcher = std::thread::spawn(move || {
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(700));
            let now = output(Command::new(&adb).args(["-s", &serial, "shell", "pidof", &id])).map(|t| t.trim().to_string()).unwrap_or_default();
            if now != process {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = Command::new("kill").arg(logcat_id.to_string()).status();
            }
        }
    });
    Ok(Launched { child, watcher: Some(watcher), done })
}

/// Closes the app, where opening it again would not.
fn close(d: &Device, app: &Built) {
    match (d.platform, d.kind) {
        (Platform::Ios, Kind::Simulator) => {
            let _ = Command::new("xcrun").args(["simctl", "terminate", &d.id, &app.id]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        (Platform::Android, _) => {
            if let Some(adb) = adb() {
                let _ = Command::new(adb).args(["-s", &d.id, "shell", "am", "force-stop", &app.id]).status();
            }
        }
        // devicectl's console ends the app when it is stopped.
        _ => {}
    }
}

// ---------------------------------------------------------------- the command

/// What `uni run --ios` and `--android` were asked.
pub struct Request<'a> {
    pub platform: Option<Platform>,
    pub device: Option<&'a str>,
    pub args: &'a [String],
    pub watch: bool,
}

/// The files a program is made of, with when each was last written (`dev::sources`).
pub type Sources = Vec<(PathBuf, Option<std::time::SystemTime>)>;

/// `files` with when each was last written, for `written_since` to compare with later.
pub fn stamped(files: Vec<PathBuf>) -> Sources {
    files.into_iter().map(|p| {
        let t = modified(&p);
        (p, t)
    }).collect()
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The files written since they were stamped.
fn written_since(files: &[(PathBuf, Option<std::time::SystemTime>)]) -> Vec<PathBuf> {
    files.iter().filter(|(p, t)| modified(p) != *t).map(|(p, _)| p.clone()).collect()
}

/// `uni run --ios|--android [--device NAME] [--watch] [FILE] [ARGS...]`. `build` loads the
/// program for the device and makes its app, saying what went wrong itself, as `uni build`
/// does; it gives the files to watch either way.
pub fn run(req: Request, build: &dyn Fn(&Device) -> (Option<Built>, Sources)) -> i32 {
    let platforms = match req.platform {
        Some(p) => vec![p],
        None => vec![Platform::Ios, Platform::Android],
    };
    let devices = {
        let _s = ui::Spinner::start("Looking for devices");
        list(&platforms)
    };
    let mut device = match choose(&devices, req.platform, req.device, &ask_terminal) {
        Ok(d) => d,
        Err(e) => {
            ui::error(&e);
            return 2;
        }
    };
    if let Some(why) = &device.blocked {
        ui::error(&format!("{} cannot run apps yet: {}", device.describe(), why));
        return 2;
    }
    if let Err(e) = start(&mut device) {
        ui::error(&e);
        return 1;
    }
    let mut changed: Vec<PathBuf> = vec![];
    let mut running: Option<(Launched, Built)> = None;
    loop {
        if !changed.is_empty() {
            let names: Vec<String> = changed.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
            crate::dev::note("↻", &format!("{} changed; building again", names.join(", ")));
        }
        let (built, files) = build(&device);
        match built {
            Some(app) => {
                if let Some((old, old_app)) = running.take() {
                    old.stop();
                    close(&device, &old_app);
                }
                let opened = install(&device, &app).and_then(|_| launch(&device, &app, req.args));
                match opened {
                    Ok(launched) => running = Some((launched, app)),
                    Err(e) => {
                        ui::error(&e);
                        if !req.watch {
                            return 1;
                        }
                    }
                }
            }
            None if !req.watch => return 1,
            None => crate::dev::note("✗", "the build failed; what ran before goes on running"),
        }
        // With no files to watch, nothing could be built (no C compiler for the device): a
        // change would not help.
        if !req.watch || files.is_empty() {
            return running.map(|(l, _)| l.wait()).unwrap_or(1);
        }
        if running.is_some() {
            crate::dev::note("…", "watching for changes; ^C to stop");
        }
        let mut told = false;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if let Some((l, _)) = running.as_mut() {
                if !l.running() && !told {
                    crate::dev::note("■", "the app ended; waiting for a change");
                    told = true;
                }
            }
            let now = written_since(&files);
            if !now.is_empty() {
                std::thread::sleep(Duration::from_millis(40));
                changed = now;
                break;
            }
        }
    }
}

/// Where a device's app is built: in Uni's cache, by project and device, so that each run
/// replaces the last.
pub fn build_dir(entry: &str, d: &Device) -> PathBuf {
    let root = crate::modules::project_root(Path::new(&crate::entry_path(entry)), None);
    let root = root.canonicalize().unwrap_or(root);
    let mut h = crate::sha256::Sha256::new();
    h.update(root.to_string_lossy().as_bytes());
    let hash = h.hex();
    let kind = match (d.platform, d.kind) {
        (Platform::Ios, Kind::Simulator) => "ios-simulator",
        (Platform::Ios, _) => "ios",
        (Platform::Android, _) => "android",
    };
    crate::pkg::home().join("cache").join("run").join(format!("{}-{}", &hash[..12], kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(platform: Platform, kind: Kind, name: &str, running: bool) -> Device {
        Device { platform, kind, id: format!("{}-id", name), name: name.into(), os: String::new(), running, abi: String::new(), blocked: None }
    }

    #[test]
    fn simulators_are_read_newest_first() {
        let text = r#"{"devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-26-4": [{"udid": "A", "name": "iPhone 17", "state": "Shutdown", "isAvailable": true}],
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-0": [{"udid": "W", "name": "Apple Watch", "state": "Shutdown", "isAvailable": true}],
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [{"udid": "B", "name": "iPhone 18 Pro", "state": "Booted", "isAvailable": true}, {"udid": "C", "name": "Gone", "state": "Shutdown", "isAvailable": false}]
        }}"#;
        let got = parse_simctl(text);
        assert_eq!(got.iter().map(|d| (d.id.as_str(), d.os.as_str(), d.running)).collect::<Vec<_>>(), vec![("B", "iOS 27.0", true), ("A", "iOS 26.4", false)]);
    }

    #[test]
    fn phones_are_read_from_devicectl() {
        let text = r#"{"result": {"devices": [
            {"identifier": "X", "properties": {"connection": {"pairingState": "paired", "state": "connected", "transportType": "wired"},
                "hardware": {"udid": "00008150-001", "reality": "physical", "platform": "iOS"},
                "software": {"osVersionNumber": {"stringValue": "27.2.1"}},
                "state": {"name": "Ana's iPhone", "developerModeStatus": {"enabled": {"mode": 1}}}}},
            {"identifier": "S", "properties": {"connection": {"pairingState": "paired", "state": "connected"}, "hardware": {"udid": "SIM", "reality": "simulated", "platform": "iOS"}, "state": {"name": "iPhone 17"}}},
            {"identifier": "Y", "hardwareProperties": {"udid": "00008150-002", "reality": "physical", "platform": "iOS"},
                "deviceProperties": {"name": "Old iPad", "osVersionNumber": "18.1", "developerModeStatus": "disabled"},
                "connectionProperties": {"pairingState": "paired", "tunnelState": "disconnected"}},
            {"identifier": "W", "properties": {"connection": {"pairingState": "paired", "state": "disconnected", "transportType": "localNetwork"}, "hardware": {"udid": "00008150-004", "reality": "physical", "platform": "iOS"}, "state": {"name": "On Wi-Fi"}}},
            {"identifier": "Z", "hardwareProperties": {"udid": "00008150-003", "reality": "physical", "platform": "iOS"}, "deviceProperties": {"name": "Away"}, "connectionProperties": {"pairingState": "paired", "tunnelState": "unavailable"}}
        ]}}"#;
        let got = parse_devicectl(text);
        assert_eq!(got.len(), 3, "{:?}", got);
        assert_eq!((got[2].name.as_str(), got[2].running), ("On Wi-Fi", true), "a phone on the network is there");
        assert_eq!((got[0].name.as_str(), got[0].os.as_str(), got[0].running, got[0].blocked.is_none()), ("Ana's iPhone", "iOS 27.2.1", true, true));
        assert_eq!((got[1].name.as_str(), got[1].running), ("Old iPad", false));
        assert!(got[1].blocked.as_deref().unwrap().contains("Developer Mode"));
    }

    #[test]
    fn adb_devices_are_read() {
        let text = "* daemon started successfully\nList of devices attached\nemulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:1\nR5CT1234       unauthorized usb:1-1 transport_id:2\n\n";
        assert_eq!(parse_adb_devices(text), vec![("emulator-5554".into(), "device".into(), "sdk gphone64 arm64".into()), ("R5CT1234".into(), "unauthorized".into(), "".into())]);
        assert!(parse_adb_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn one_running_device_is_chosen_without_asking() {
        let devices = [dev(Platform::Ios, Kind::Simulator, "iPhone 18 Pro", false), dev(Platform::Ios, Kind::Simulator, "iPhone 17", true), dev(Platform::Android, Kind::Emulator, "Pixel_10", false)];
        let never = |_: &[Device]| -> Option<usize> { panic!("asked") };
        assert_eq!(choose(&devices, Some(Platform::Ios), None, &never).unwrap().name, "iPhone 17");
        // Nothing running on Android: its emulator is started.
        assert_eq!(choose(&devices, Some(Platform::Android), None, &never).unwrap().name, "Pixel_10");
    }

    #[test]
    fn several_running_devices_are_asked_about() {
        let devices = [dev(Platform::Ios, Kind::Phone, "Ana's iPhone", true), dev(Platform::Ios, Kind::Simulator, "iPhone 17", true)];
        assert_eq!(choose(&devices, Some(Platform::Ios), None, &|d: &[Device]| Some(d.len() - 1)).unwrap().name, "iPhone 17");
        // No one to ask: the first, the phone.
        assert_eq!(choose(&devices, Some(Platform::Ios), None, &|_: &[Device]| None).unwrap().name, "Ana's iPhone");
    }

    #[test]
    fn with_nothing_running_the_newest_iphone_simulator_starts() {
        let devices = [dev(Platform::Ios, Kind::Phone, "Away", false), dev(Platform::Ios, Kind::Simulator, "iPad Pro", false), dev(Platform::Ios, Kind::Simulator, "iPhone 18 Pro", false)];
        assert_eq!(choose(&devices, Some(Platform::Ios), None, &|_: &[Device]| None).unwrap().name, "iPhone 18 Pro");
        assert!(choose(&[], Some(Platform::Ios), None, &|_: &[Device]| None).is_err());
    }

    #[test]
    fn a_device_is_named_by_id_or_name() {
        let mut a = dev(Platform::Ios, Kind::Simulator, "iPhone 17", false);
        a.id = "OLD".into();
        let mut b = dev(Platform::Ios, Kind::Simulator, "iPhone 17", true);
        b.id = "NEW".into();
        let c = dev(Platform::Ios, Kind::Simulator, "iPhone 17 Pro", false);
        let devices = [a, b, c, dev(Platform::Android, Kind::Phone, "Pixel 8", true)];
        let none = |_: &[Device]| None;
        assert_eq!(choose(&devices, None, Some("old"), &none).unwrap().id, "OLD");
        assert_eq!(choose(&devices, None, Some("iphone 17"), &none).unwrap().id, "NEW", "of two with the name, the running one");
        assert_eq!(choose(&devices, None, Some("pixel"), &none).unwrap().name, "Pixel 8");
        assert!(choose(&devices, None, Some("iphone"), &none).unwrap_err().contains("names 3 devices"));
        assert!(choose(&devices, Some(Platform::Android), Some("iphone 17"), &none).unwrap_err().contains("no Android device is called"));
    }

    #[test]
    fn launch_errors_say_what_to_do() {
        let locked = "ERROR: The application failed to launch.\n    NSLocalizedFailureReason = Unable to launch dev.x.y because the device was not, or could not be, unlocked.\n";
        assert_eq!(launch_error(locked, "Ana's iPhone").unwrap(), "Ana's iPhone is locked: unlock it, and run again");
        assert!(launch_error("ERROR: ... its profile has not been explicitly trusted by the user.", "P").unwrap().contains("VPN & Device Management"));
        assert!(launch_error("ERROR: something else", "P").is_none());
        assert!(launched_line("Launched application with dev.x.y bundle identifier.", "dev.x.y") && launched_line("dev.x.y: 81", "dev.x.y") && !launched_line("dev.x.y: hi", "dev.x.y"));
    }

    #[test]
    fn the_tools_own_lines_are_left_out() {
        assert!(tool_line("Launched application with dev.x.y bundle identifier.", "dev.x.y"));
        assert!(tool_line("Waiting for the application to terminate…", "dev.x.y"));
        assert!(tool_line("dev.x.y: 4321", "dev.x.y"));
        assert!(tool_line("objc[18552]: Class UIAccessibilityLoaderWebShared is implemented in both /Library/A and /Library/B. One of the duplicates must be removed or renamed.", "dev.x.y"));
        assert!(!tool_line("dev.x.y: hello", "dev.x.y"));
        assert!(!tool_line("count 1", "dev.x.y"));
    }
}
