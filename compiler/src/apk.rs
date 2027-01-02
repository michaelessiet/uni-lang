//! `uni build --app --target android`: an APK, described by the `[app]` table of `uni.toml` and
//! its `[app.android]` table (`app.rs`):
//!
//! ```toml
//! [app.android]
//! permissions = ["INTERNET"]           # short for android.permission.INTERNET
//! version_code = 7                     # by default from `version`: 1.2.3 is 1002003
//! icon_foreground = "icon-fg.png"      # an adaptive icon, with
//! icon_background = "#1E1E2E"
//! keystore = "android/release.jks"     # by default the debug key, as Android Studio's
//! key_alias = "release"
//! code = "android/classes.dex"         # Java of the app's own, compiled, for its native code
//! backup = false                       # Android does not copy the app's files to a backup
//! ```
//!
//! The program is built as a library, `lib/<abi>/libmain.so`, for Android's own NativeActivity,
//! which needs no Java code: `src/android_app.c` starts the program's `main` on a thread of its
//! own when the app opens, sends what it prints to the log, and ends the app's process when
//! `main` returns. The assets folder becomes the APK's `assets/`, which the program reads with
//! `AAssetManager`.
//!
//! The APK is made with the Android SDK's tools, as Android Studio makes one: `aapt2` compiles
//! the manifest and the icons (at the five densities, from the `[app]` icon) and adds the
//! assets; the library is added to it uncompressed, and `zipalign` puts it on a 16 KB boundary,
//! so that Android maps it from the APK as it is; `apksigner` signs it (scheme v3).
//! The SDK is found as the NDK is (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, Android Studio's folder,
//! or the SDK the NDK is in), with its newest build tools and platform.

use crate::app::App;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The densities of Android's screens, and a launcher icon's size in pixels at each: 48 dp.
const DENSITIES: &[(&str, u32)] = &[("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)];

/// An adaptive icon's layers are 108 dp, of which the middle 72 are shown, in a shape the
/// launcher chooses.
const ADAPTIVE: u32 = 108;

/// The Android ABI of a processor.
pub fn abi(arch: &str) -> Option<&'static str> {
    match arch {
        "aarch64" => Some("arm64-v8a"),
        "x86_64" => Some("x86_64"),
        _ => None,
    }
}

/// The Android SDK's tools that make an APK.
#[derive(Debug, Clone)]
pub struct Sdk {
    pub build_tools: PathBuf,
    /// The newest platform's `android.jar`, which `aapt2` links the manifest against.
    pub android_jar: PathBuf,
    /// Its API level: the app's `targetSdkVersion`.
    pub platform: u32,
}

impl Sdk {
    /// Whether the build tools' `zipalign` can put the library on a 16 KB page boundary (`-P 16`
    /// came with build tools 35). Older ones align it to 4 KB, which devices with 16 KB pages
    /// cannot load the library from.
    pub fn aligns_16k(&self) -> bool {
        self.build_tools.file_name().is_some_and(|n| version_key(&n.to_string_lossy())[0] >= 35)
    }
}

impl Sdk {
    pub fn tool(&self, name: &str) -> PathBuf {
        self.build_tools.join(if cfg!(windows) { format!("{}.exe", name) } else { name.to_string() })
    }
}

/// Versions sorted as numbers: `36.0.0` after `9.0.0`, and a release after its candidates.
fn version_key(name: &str) -> Vec<u64> {
    let (base, rc) = match name.split_once("-rc") {
        Some((b, rc)) => (b, rc.parse::<u64>().unwrap_or(0)),
        None => (name, u64::MAX),
    };
    let mut key: Vec<u64> = base.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    key.resize(3, 0);
    key.push(rc);
    key
}

/// Where the Android SDK is, as `android_ndk` looks for the NDK: `ANDROID_HOME`,
/// `ANDROID_SDK_ROOT`, the SDK that holds the NDK (`SDK/ndk/VERSION`), then Android Studio's
/// folder. The first with build tools and a platform is taken.
pub fn find_sdk(env: impl Fn(&str) -> Option<String>, home: Option<PathBuf>, ndk: Option<&Path>) -> Result<Sdk, String> {
    let mut sdks: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(|v| env(v)).filter(|d| !d.is_empty()).map(PathBuf::from).collect();
    if let Some(sdk) = ndk.and_then(|n| n.parent()).filter(|p| p.file_name().is_some_and(|n| n == "ndk")).and_then(|p| p.parent()) {
        sdks.push(sdk.to_path_buf());
    }
    if let Some(h) = &home {
        sdks.push(h.join("Library/Android/sdk"));
        sdks.push(h.join("Android/Sdk"));
    }
    let mut missing = None;
    for sdk in &sdks {
        let tools = ["aapt2", "zipalign"];
        let build_tools = std::fs::read_dir(sdk.join("build-tools")).into_iter().flatten().flatten().filter(|e| {
            let p = e.path();
            tools.iter().all(|t| p.join(if cfg!(windows) { format!("{}.exe", t) } else { t.to_string() }).is_file()) && p.join("lib").join("apksigner.jar").is_file()
        });
        let build_tools = build_tools.map(|e| (version_key(&e.file_name().to_string_lossy()), e.path())).max().map(|(_, p)| p);
        let platforms = std::fs::read_dir(sdk.join("platforms")).into_iter().flatten().flatten().filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            // `android-35`; `android-34-ext12` is an extension of 34, after 34 itself.
            let level: u32 = name.strip_prefix("android-")?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            let jar = e.path().join("android.jar");
            jar.is_file().then(|| ((level, name.len() == format!("android-{}", level).len()), level, jar))
        });
        let platform = platforms.max_by_key(|p| p.0);
        match (build_tools, platform) {
            (Some(build_tools), Some((_, platform, android_jar))) => return Ok(Sdk { build_tools, android_jar, platform }),
            (None, _) if sdk.is_dir() => missing = missing.or(Some(format!("the Android SDK at {} has no build tools: install them with Android Studio's SDK Manager (SDK Tools, Android SDK Build-Tools)", sdk.display()))),
            (_, None) if sdk.is_dir() => missing = missing.or(Some(format!("the Android SDK at {} has no platform: install one with Android Studio's SDK Manager (SDK Platforms)", sdk.display()))),
            _ => {}
        }
    }
    Err(missing.unwrap_or_else(|| "no Android SDK was found: install Android Studio, which brings it, or set ANDROID_HOME to an SDK's folder".into()))
}

/// The folder of Java's programs (`java`, `keytool`), which `apksigner` needs: the one on the
/// `PATH`, else `JAVA_HOME`'s, else the one Android Studio brings.
pub fn java_bin(env: impl Fn(&str) -> Option<String>, home: Option<PathBuf>) -> Result<PathBuf, String> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    if let Some(path) = env("PATH") {
        if let Some(dir) = std::env::split_paths(&path).find(|d| d.join(exe).is_file()) {
            return Ok(dir);
        }
    }
    let mut dirs: Vec<PathBuf> = env("JAVA_HOME").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("bin")).into_iter().collect();
    dirs.push(PathBuf::from("/Applications/Android Studio.app/Contents/jbr/Contents/Home/bin"));
    if let Some(h) = &home {
        dirs.push(h.join("Applications/Android Studio.app/Contents/jbr/Contents/Home/bin"));
        dirs.push(h.join("android-studio/jbr/bin"));
    }
    dirs.push(PathBuf::from("/opt/android-studio/jbr/bin"));
    dirs.push(PathBuf::from("/usr/local/android-studio/jbr/bin"));
    dirs.into_iter().find(|d| d.join(exe).is_file()).ok_or_else(|| "signing an APK needs Java, for the Android SDK's apksigner: install a JDK, or Android Studio, which brings one, or set JAVA_HOME".into())
}

/// The app's `versionCode`: `[app.android] version_code`, else its version as a number, each
/// part below 1000: 1.2.3 is 1002003.
pub fn version_code(app: &App) -> Result<u32, String> {
    if let Some(c) = app.android.version_code {
        return Ok(c);
    }
    let parts: Vec<u64> = app.version.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let part = |i: usize| parts.get(i).copied().unwrap_or(0);
    if part(1) >= 1000 || part(2) >= 1000 || part(0) > 2100 {
        return Err(format!("version {} cannot be made into an Android version code: give one, `version_code = N` in [app.android]", app.version));
    }
    Ok((part(0) * 1_000_000 + part(1) * 1_000 + part(2)).clamp(1, 2_100_000_000) as u32)
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A string as Android's resource files take it: quotes, apostrophes and backslashes escaped,
/// and a first `@` or `?` too, which would make it a reference.
fn resource_string(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' | '"' | '\'' => {
                out.push('\\');
                out.push(c);
            }
            '@' | '?' if i == 0 => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    xml(&out)
}

/// The changes of configuration the activity handles itself rather than being made again, each
/// with the Android platform whose `android.jar` names it (aapt2 refuses a name it does not
/// know). Every change a person can make while the app runs is here: when Android makes the
/// activity again, the program goes on, but the window it draws in is new.
const CONFIG_CHANGES: &[(&str, u32)] = &[
    ("mcc", 1),
    ("mnc", 1),
    ("locale", 1),
    ("touchscreen", 1),
    ("keyboard", 1),
    ("keyboardHidden", 1),
    ("navigation", 1),
    ("orientation", 1),
    ("screenLayout", 3),
    ("fontScale", 1),
    ("uiMode", 8),
    ("screenSize", 13),
    ("smallestScreenSize", 13),
    ("layoutDirection", 17),
    ("density", 24),
    ("colorMode", 26),
    ("fontWeightAdjustment", 31),
    ("grammaticalGender", 34),
];

/// `AndroidManifest.xml`, for the SDK's Android platform `platform`. The activity is Android's
/// own NativeActivity, so the APK holds no code but the library and the app's `code`.
pub fn manifest(app: &App, with_icon: bool, platform: u32) -> String {
    let mut s = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"{}\">\n", xml(&app.id));
    for p in &app.android.permissions {
        s.push_str(&format!("    <uses-permission android:name=\"{}\"/>\n", xml(p)));
    }
    s.push_str("    <application android:label=\"@string/app_name\"");
    if with_icon {
        s.push_str(" android:icon=\"@mipmap/ic_launcher\"");
    }
    if app.android.backup == Some(false) {
        s.push_str(" android:allowBackup=\"false\"");
    }
    s.push_str(&format!(" android:hasCode=\"{}\" android:extractNativeLibs=\"false\">\n", app.android.code.is_some()));
    s.push_str("        <activity android:name=\"android.app.NativeActivity\" android:exported=\"true\" android:label=\"@string/app_name\"\n");
    // The window is the program's whole: a title bar of Android's would lie unseen behind it, and be read aloud.
    s.push_str("            android:theme=\"@android:style/Theme.DeviceDefault.Light.NoActionBar\"\n");
    let changes: Vec<&str> = CONFIG_CHANGES.iter().filter(|(_, since)| *since <= platform).map(|(name, _)| *name).collect();
    s.push_str(&format!("            android:configChanges=\"{}\">\n", changes.join("|")));
    s.push_str("            <meta-data android:name=\"android.app.lib_name\" android:value=\"main\"/>\n");
    s.push_str("            <intent-filter>\n                <action android:name=\"android.intent.action.MAIN\"/>\n                <category android:name=\"android.intent.category.LAUNCHER\"/>\n            </intent-filter>\n");
    s.push_str("        </activity>\n    </application>\n</manifest>\n");
    s
}

/// The files of the app's `res` folder, by their paths in it: its name, and its icon at each
/// density, or its adaptive icon's layers. `Ok` with the files, and whether there is an icon.
pub fn resources(app: &App) -> Result<(Vec<(String, Vec<u8>)>, bool), String> {
    let mut files = vec![("values/strings.xml".to_string(), format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <string name=\"app_name\">{}</string>\n</resources>\n", resource_string(&app.name)).into_bytes())];
    let read = |path: &Path, what: &str| -> Result<crate::png::Image, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read the {} {}: {}", what, path.display(), e))?;
        let img = crate::png::decode(&bytes).map_err(|e| format!("the {} {}: {}", what, path.display(), e))?;
        if img.width != img.height {
            return Err(format!("the {} {} is {} by {} pixels; it should be square", what, path.display(), img.width, img.height));
        }
        Ok(img)
    };
    // Every Android this builds for (API 29 on) shows an adaptive icon where there is one.
    if let (Some(fg), Some(bg)) = (&app.android.icon_foreground, &app.android.icon_background) {
        let img = read(fg, "icon foreground")?;
        for &(density, size) in DENSITIES {
            let px = size * ADAPTIVE / 48;
            files.push((format!("mipmap-{}/ic_launcher_foreground.png", density), crate::png::encode(&crate::png::resize(&img, px, px))));
        }
        files.push(("values/colors.xml".into(), format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <color name=\"ic_launcher_background\">{}</color>\n</resources>\n", xml(bg)).into_bytes()));
        files.push((
            "mipmap-anydpi-v26/ic_launcher.xml".into(),
            b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <background android:drawable=\"@color/ic_launcher_background\"/>\n    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\"/>\n</adaptive-icon>\n".to_vec(),
        ));
        return Ok((files, true));
    }
    let Some(icon) = &app.icon else { return Ok((files, false)) };
    let img = read(icon, "icon")?;
    for &(density, size) in DENSITIES {
        files.push((format!("mipmap-{}/ic_launcher.png", density), crate::png::encode(&crate::png::resize(&img, size, size))));
    }
    Ok((files, true))
}

/// The size an icon should be for the largest density: 192 pixels, or 432 for an adaptive
/// icon's foreground. `None` when it is large enough, or there is none.
pub fn small_icon(app: &App) -> Option<(PathBuf, u32, u32)> {
    let (path, want) = match (&app.android.icon_foreground, &app.icon) {
        (Some(fg), _) => (fg, 192 * ADAPTIVE / 48),
        (None, Some(icon)) => (icon, 192),
        _ => return None,
    };
    let img = std::fs::read(path).ok().and_then(|b| crate::png::decode(&b).ok())?;
    (img.width < want).then(|| (path.clone(), img.width, want))
}

fn u16_at(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}

fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

/// A zip file with one more file in it, stored as it is (not compressed), after the others.
/// `aapt2` cannot add a library to the APK it makes; this does, as `zip -0` would.
pub fn zip_add_stored(zip: &[u8], name: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "the APK aapt2 made is not a zip file this can read".to_string();
    // The end of the central directory: 22 bytes, then a comment of up to 64 KB.
    let end = (0..zip.len().saturating_sub(21)).rev().take(65_536 + 22).find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or_else(bad)?;
    let (count, cd_size, cd_at) = (u16_at(zip, end + 10), u32_at(zip, end + 12), u32_at(zip, end + 16));
    if count == 0xffff || cd_at == 0xffff_ffff || cd_at + cd_size > end || zip.len() as u64 + data.len() as u64 > 0xffff_0000 {
        return Err(bad());
    }
    let crc = crate::png::crc32(&[data]).to_le_bytes();
    let size = (data.len() as u32).to_le_bytes();
    let name_len = (name.len() as u16).to_le_bytes();
    // 1 January 1980, the first time a zip file can say: the same bytes for the same program.
    let (time, date) = (0u16.to_le_bytes(), 0x21u16.to_le_bytes());
    let mut out = zip[..cd_at].to_vec();
    let local_at = (out.len() as u32).to_le_bytes();
    out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 10, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&time);
    out.extend_from_slice(&date);
    out.extend_from_slice(&crc);
    out.extend_from_slice(&size);
    out.extend_from_slice(&size);
    out.extend_from_slice(&name_len);
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(data);
    let new_cd_at = out.len();
    out.extend_from_slice(&zip[cd_at..cd_at + cd_size]);
    out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 10, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&time);
    out.extend_from_slice(&date);
    out.extend_from_slice(&crc);
    out.extend_from_slice(&size);
    out.extend_from_slice(&size);
    out.extend_from_slice(&name_len);
    out.extend_from_slice(&[0; 12]);
    out.extend_from_slice(&local_at);
    out.extend_from_slice(name.as_bytes());
    let new_cd_size = out.len() - new_cd_at;
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&((count + 1) as u16).to_le_bytes());
    out.extend_from_slice(&((count + 1) as u16).to_le_bytes());
    out.extend_from_slice(&(new_cd_size as u32).to_le_bytes());
    out.extend_from_slice(&(new_cd_at as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    Ok(out)
}

/// How the APK is signed: with `[app.android] keystore`, its password from
/// `UNI_ANDROID_KEYSTORE_PASSWORD` (and its key's from `UNI_ANDROID_KEY_PASSWORD`, if it has
/// one of its own), or with the debug key, as Android Studio signs a debug build.
#[derive(Debug, PartialEq)]
pub enum Signing {
    Debug(PathBuf),
    Keystore { path: PathBuf, alias: Option<String>, key_password: bool },
}

pub const STORE_PASSWORD: &str = "UNI_ANDROID_KEYSTORE_PASSWORD";
pub const KEY_PASSWORD: &str = "UNI_ANDROID_KEY_PASSWORD";

impl Signing {
    pub fn of(app: &App, env: impl Fn(&str) -> Option<String>, home: Option<PathBuf>) -> Result<Signing, String> {
        if let Some(path) = &app.android.keystore {
            if env(STORE_PASSWORD).is_none_or(|p| p.is_empty()) {
                return Err(format!("signing with the keystore {} needs its password in {}", path.display(), STORE_PASSWORD));
            }
            return Ok(Signing::Keystore { path: path.clone(), alias: app.android.key_alias.clone(), key_password: env(KEY_PASSWORD).is_some_and(|p| !p.is_empty()) });
        }
        // Where Android's tools keep the debug key: `ANDROID_USER_HOME`, else `~/.android`.
        let dir = match env("ANDROID_USER_HOME").filter(|d| !d.is_empty()) {
            Some(d) => PathBuf::from(d),
            None => home.ok_or("there is no home folder for the debug key: set ANDROID_USER_HOME")?.join(".android"),
        };
        Ok(Signing::Debug(dir.join("debug.keystore")))
    }

    /// `apksigner sign`'s arguments, before the files: no password is on the command line.
    pub fn apksigner_args(&self) -> Vec<String> {
        match self {
            Signing::Debug(ks) => ["--ks", &ks.display().to_string(), "--ks-pass", "pass:android", "--key-pass", "pass:android", "--ks-key-alias", "androiddebugkey"].iter().map(|s| s.to_string()).collect(),
            Signing::Keystore { path, alias, key_password } => {
                let mut a = vec!["--ks".to_string(), path.display().to_string(), "--ks-pass".into(), format!("env:{}", STORE_PASSWORD)];
                if *key_password {
                    a.extend(["--key-pass".into(), format!("env:{}", KEY_PASSWORD)]);
                }
                if let Some(alias) = alias {
                    a.extend(["--ks-key-alias".into(), alias.clone()]);
                }
                a
            }
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Signing::Debug(_) => "with the debug key".into(),
            Signing::Keystore { path, alias, .. } => format!("with {}{}", path.display(), alias.as_ref().map(|a| format!(", key {}", a)).unwrap_or_default()),
        }
    }
}

fn run(tool: &Path, args: &[String], env: &[(&str, String)]) -> Result<String, String> {
    let name = tool.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut cmd = Command::new(tool);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).to_string()),
        Ok(o) => Err(format!("{} failed: {}{}", name, String::from_utf8_lossy(&o.stderr).trim(), String::from_utf8_lossy(&o.stdout).trim())),
        Err(e) => Err(format!("cannot run {}: {}", tool.display(), e)),
    }
}

/// Makes the debug key, as Android Studio does the first time it builds an app.
fn make_debug_key(java: &Path, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
    }
    let keytool = java.join(if cfg!(windows) { "keytool.exe" } else { "keytool" });
    let args: Vec<String> = ["-genkeypair", "-keystore", &path.display().to_string(), "-storepass", "android", "-alias", "androiddebugkey", "-keypass", "android", "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000", "-dname", "CN=Android Debug,O=Android,C=US"].iter().map(|s| s.to_string()).collect();
    run(&keytool, &args, &[]).map(|_| ())
}

/// What `package` puts together.
pub struct Parts<'a> {
    pub app: &'a App,
    pub sdk: &'a Sdk,
    pub java: &'a Path,
    pub signing: &'a Signing,
    /// The program, built as a library for NativeActivity.
    pub library: &'a Path,
    pub abi: &'a str,
    /// The lowest API level the app runs on: the target's.
    pub api: u32,
    /// The project's root, whose assets folder becomes the APK's `assets/`.
    pub root: &'a Path,
    /// A folder for the files on the way, which the caller removes.
    pub work: &'a Path,
}

/// Makes the APK at `out`.
pub fn package(p: &Parts, out: &Path) -> Result<(), String> {
    let write = |path: &Path, bytes: &[u8]| -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {}", path.display(), e))
    };
    let (res, with_icon) = resources(p.app)?;
    for (name, bytes) in &res {
        write(&p.work.join("res").join(name), bytes)?;
    }
    let manifest_path = p.work.join("AndroidManifest.xml");
    write(&manifest_path, manifest(p.app, with_icon, p.sdk.platform).as_bytes())?;
    // The assets the program was checked against: those `assets::list` gives.
    let names = crate::assets::list(p.root);
    let assets = p.work.join("assets");
    for name in &names {
        let from = crate::assets::folder(p.root).join(name);
        let bytes = std::fs::read(&from).map_err(|e| format!("cannot read the asset {}: {}", from.display(), e))?;
        write(&assets.join(name), &bytes)?;
    }
    let compiled = p.work.join("res.zip");
    let s = |p: &Path| p.display().to_string();
    run(&p.sdk.tool("aapt2"), &["compile".into(), "--dir".into(), s(&p.work.join("res")), "-o".into(), s(&compiled)], &[])?;
    let linked = p.work.join("linked.apk");
    let mut link: Vec<String> = vec!["link".into(), "-o".into(), s(&linked), "-I".into(), s(&p.sdk.android_jar), "--manifest".into(), s(&manifest_path)];
    link.extend(["--min-sdk-version".into(), p.api.to_string(), "--target-sdk-version".into(), p.sdk.platform.max(p.api).to_string()]);
    link.extend(["--version-code".into(), version_code(p.app)?.to_string(), "--version-name".into(), p.app.version.clone()]);
    if !names.is_empty() {
        link.extend(["-A".into(), s(&assets)]);
    }
    link.push(s(&compiled));
    run(&p.sdk.tool("aapt2"), &link, &[])?;
    let mut apk = std::fs::read(&linked).map_err(|e| format!("cannot read {}: {}", linked.display(), e))?;
    if let Some(path) = &p.app.android.code {
        let code = std::fs::read(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        apk = zip_add_stored(&apk, "classes.dex", &code)?;
    }
    let library = std::fs::read(p.library).map_err(|e| format!("cannot read {}: {}", p.library.display(), e))?;
    let unaligned = p.work.join("unaligned.apk");
    write(&unaligned, &zip_add_stored(&apk, &format!("lib/{}/libmain.so", p.abi), &library)?)?;
    let aligned = p.work.join("aligned.apk");
    let page: Vec<String> = if p.sdk.aligns_16k() { vec!["-P".into(), "16".into()] } else { vec!["-p".into()] };
    run(&p.sdk.tool("zipalign"), &[page, vec!["-f".into(), "4".into(), s(&unaligned), s(&aligned)]].concat(), &[])?;
    if let Signing::Debug(ks) = p.signing {
        if !ks.is_file() {
            make_debug_key(p.java, ks)?;
        }
    }
    let signed = p.work.join("signed.apk");
    let jar = p.sdk.build_tools.join("lib").join("apksigner.jar");
    let mut args = vec!["-jar".to_string(), s(&jar), "sign".into()];
    args.extend(p.signing.apksigner_args());
    // Signature scheme v3, which every Android from 9 checks (apksigner adds v2 only for older
    // ones), and not the JAR signature of Android 6 and before.
    args.extend(["--v1-signing-enabled".into(), "false".into()]);
    args.extend(["--min-sdk-version".into(), p.api.to_string(), "--out".into(), s(&signed), s(&aligned)]);
    run(&p.java.join(if cfg!(windows) { "java.exe" } else { "java" }), &args, &[])?;
    // Moved into place whole, so an APK is never half written.
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
    }
    let tmp = out.with_file_name(format!(".{}.tmp{}", out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), std::process::id()));
    std::fs::copy(&signed, &tmp).and_then(|_| std::fs::rename(&tmp, out)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {}", out.display(), e)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Android, Mac};

    fn app() -> App {
        App { name: "Notes & Co's \"best\"".into(), id: "dev.example.notes".into(), id_given: true, version: "1.2.3".into(), icon: None, args: vec![], mac: Mac::default(), android: Android::default(), ios: Default::default() }
    }

    #[test]
    fn version_codes() {
        let mut a = app();
        assert_eq!(version_code(&a).unwrap(), 1_002_003);
        a.version = "0.1".into();
        assert_eq!(version_code(&a).unwrap(), 1_000);
        a.version = "0".into();
        assert_eq!(version_code(&a).unwrap(), 1);
        a.version = "1.1000.0".into();
        assert!(version_code(&a).unwrap_err().contains("version_code = N"));
        a.android.version_code = Some(42);
        assert_eq!(version_code(&a).unwrap(), 42);
    }

    #[test]
    fn manifest_and_strings() {
        let mut a = app();
        a.android.permissions = vec!["android.permission.INTERNET".into()];
        let m = manifest(&a, true, 35);
        assert!(m.contains("package=\"dev.example.notes\""));
        assert!(m.contains("<uses-permission android:name=\"android.permission.INTERNET\"/>"));
        assert!(m.contains("android:icon=\"@mipmap/ic_launcher\""));
        assert!(m.contains("android:name=\"android.app.NativeActivity\"") && m.contains("android:value=\"main\""));
        assert!(m.contains("android:hasCode=\"false\""));
        assert!(!manifest(&a, false, 35).contains("android:icon") && !m.contains("allowBackup"));
        a.android.code = Some("classes.dex".into());
        a.android.backup = Some(false);
        let coded = manifest(&a, true, 35);
        assert!(coded.contains("android:hasCode=\"true\"") && coded.contains("android:allowBackup=\"false\""));
        a.android = Android { permissions: a.android.permissions.clone(), ..Android::default() };
        // Every change a person can make is handled, as far as the platform knows its name.
        for change in ["orientation", "screenSize", "uiMode", "fontScale", "fontWeightAdjustment", "colorMode", "touchscreen", "mcc|mnc", "locale", "grammaticalGender"] {
            assert!(m.contains(change), "{} is not in {}", change, m);
        }
        let older = manifest(&a, true, 33);
        assert!(older.contains("fontWeightAdjustment") && !older.contains("grammaticalGender"));
        assert_eq!(resource_string("Notes & Co's \"best\""), "Notes &amp; Co\\'s \\&quot;best\\&quot;");
        assert_eq!(resource_string("@home?"), "\\@home?");
        let (files, icon) = resources(&a).unwrap();
        assert!(!icon);
        assert_eq!(files.len(), 1);
        assert!(String::from_utf8_lossy(&files[0].1).contains("<string name=\"app_name\">Notes &amp; Co\\'s"));
    }

    #[test]
    fn icons_at_each_density() {
        let dir = std::env::temp_dir().join(format!("uni-apk-icons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = crate::png::Image { width: 512, height: 512, rgba: vec![200; 512 * 512 * 4] };
        std::fs::write(dir.join("icon.png"), crate::png::encode(&img)).unwrap();
        let mut a = app();
        a.icon = Some(dir.join("icon.png"));
        let (files, icon) = resources(&a).unwrap();
        assert!(icon);
        let sizes: Vec<(String, u32)> = files.iter().filter(|f| f.0.ends_with(".png")).map(|f| (f.0.clone(), crate::png::decode(&f.1).unwrap().width)).collect();
        assert_eq!(sizes, DENSITIES.iter().map(|(d, s)| (format!("mipmap-{}/ic_launcher.png", d), *s)).collect::<Vec<_>>());
        assert_eq!(small_icon(&a), None);
        a.android.icon_foreground = Some(dir.join("icon.png"));
        a.android.icon_background = Some("#1E1E2E".into());
        let (files, _) = resources(&a).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert!(names.contains(&"mipmap-anydpi-v26/ic_launcher.xml") && names.contains(&"values/colors.xml") && names.contains(&"mipmap-xxxhdpi/ic_launcher_foreground.png"));
        assert!(!names.iter().any(|n| n.ends_with("/ic_launcher.png")));
        let fg = files.iter().find(|f| f.0 == "mipmap-xxxhdpi/ic_launcher_foreground.png").unwrap();
        assert_eq!(crate::png::decode(&fg.1).unwrap().width, 432);
        assert_eq!(small_icon(&a), None);
        let small = crate::png::Image { width: 100, height: 100, rgba: vec![0; 100 * 100 * 4] };
        std::fs::write(dir.join("small.png"), crate::png::encode(&small)).unwrap();
        a.android.icon_foreground = Some(dir.join("small.png"));
        assert_eq!(small_icon(&a), Some((dir.join("small.png"), 100, 432)));
        let wide = crate::png::Image { width: 20, height: 10, rgba: vec![0; 20 * 10 * 4] };
        std::fs::write(dir.join("wide.png"), crate::png::encode(&wide)).unwrap();
        a.android.icon_foreground = Some(dir.join("wide.png"));
        assert!(resources(&a).unwrap_err().contains("should be square"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A zip file's entries: name, method, and the stored bytes, read from its central directory.
    fn entries(zip: &[u8]) -> Vec<(String, u16, Vec<u8>)> {
        let end = (0..zip.len() - 21).rev().find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).unwrap();
        let (count, mut at) = (u16_at(zip, end + 10), u32_at(zip, end + 16));
        let mut out = vec![];
        for _ in 0..count {
            assert_eq!(zip[at..at + 4], [0x50, 0x4b, 0x01, 0x02]);
            let method = u16_at(zip, at + 10) as u16;
            let (crc, size) = (u32_at(zip, at + 16), u32_at(zip, at + 20));
            let (n, x, c) = (u16_at(zip, at + 28), u16_at(zip, at + 30), u16_at(zip, at + 32));
            let name = String::from_utf8_lossy(&zip[at + 46..at + 46 + n]).to_string();
            let local = u32_at(zip, at + 42);
            assert_eq!(zip[local..local + 4], [0x50, 0x4b, 0x03, 0x04]);
            let data_at = local + 30 + u16_at(zip, local + 26) + u16_at(zip, local + 28);
            let data = zip[data_at..data_at + size].to_vec();
            if method == 0 {
                assert_eq!(crate::png::crc32(&[&data]) as usize, crc);
            }
            out.push((name, method, data));
            at += 46 + n + x + c;
        }
        out
    }

    #[test]
    fn a_file_added_to_a_zip() {
        let empty = [0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let one = zip_add_stored(&empty, "a.txt", b"hello").unwrap();
        let two = zip_add_stored(&one, "lib/arm64-v8a/libmain.so", b"\x7fELF and more").unwrap();
        assert_eq!(entries(&two), vec![("a.txt".to_string(), 0, b"hello".to_vec()), ("lib/arm64-v8a/libmain.so".to_string(), 0, b"\x7fELF and more".to_vec())]);
        assert!(zip_add_stored(b"not a zip at all, not at all", "a", b"").is_err());
    }

    #[test]
    fn finding_the_sdk() {
        let dir = std::env::temp_dir().join(format!("uni-apk-sdk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let touch = |p: &str| {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        };
        for v in ["34.0.0", "36.0.0", "36.1.0-rc1", "9.0.0"] {
            for t in ["aapt2", "zipalign", "lib/apksigner.jar"] {
                touch(&format!("sdk/build-tools/{}/{}", v, t));
            }
        }
        touch("sdk/build-tools/37.0.0/aapt2");
        for p in ["android-34", "android-35", "android-34-ext12"] {
            touch(&format!("sdk/platforms/{}/android.jar", p));
        }
        std::fs::create_dir_all(dir.join("sdk/ndk/29.0.1/toolchains/llvm")).unwrap();
        let env = |vars: Vec<(&'static str, String)>| move |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        let sdk = find_sdk(env(vec![("ANDROID_HOME", dir.join("sdk").display().to_string())]), None, None).unwrap();
        assert_eq!(sdk.build_tools, dir.join("sdk/build-tools/36.1.0-rc1"));
        assert!(sdk.aligns_16k());
        assert!(!Sdk { build_tools: dir.join("sdk/build-tools/34.0.0"), ..sdk.clone() }.aligns_16k());
        assert_eq!((sdk.platform, sdk.android_jar.clone()), (35, dir.join("sdk/platforms/android-35/android.jar")));
        // Found from the NDK's folder too.
        let by_ndk = find_sdk(env(vec![]), None, Some(&dir.join("sdk/ndk/29.0.1"))).unwrap();
        assert_eq!(by_ndk.build_tools, sdk.build_tools);
        assert!(find_sdk(env(vec![]), None, None).unwrap_err().contains("no Android SDK was found"));
        std::fs::create_dir_all(dir.join("bare")).unwrap();
        assert!(find_sdk(env(vec![("ANDROID_HOME", dir.join("bare").display().to_string())]), None, None).unwrap_err().contains("has no build tools"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signing_keys() {
        let env = |vars: Vec<(&'static str, &'static str)>| move |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let mut a = app();
        assert_eq!(Signing::of(&a, env(vec![]), Some(PathBuf::from("/home/me"))).unwrap(), Signing::Debug(PathBuf::from("/home/me/.android/debug.keystore")));
        assert_eq!(Signing::of(&a, env(vec![("ANDROID_USER_HOME", "/elsewhere")]), None).unwrap(), Signing::Debug(PathBuf::from("/elsewhere/debug.keystore")));
        a.android.keystore = Some(PathBuf::from("release.jks"));
        assert!(Signing::of(&a, env(vec![]), None).unwrap_err().contains(STORE_PASSWORD));
        a.android.key_alias = Some("upload".into());
        let s = Signing::of(&a, env(vec![(STORE_PASSWORD, "secret")]), None).unwrap();
        let args = s.apksigner_args().join(" ");
        assert_eq!(args, "--ks release.jks --ks-pass env:UNI_ANDROID_KEYSTORE_PASSWORD --ks-key-alias upload");
        assert!(!args.contains("secret"));
        let s = Signing::of(&a, env(vec![(STORE_PASSWORD, "secret"), (KEY_PASSWORD, "other")]), None).unwrap();
        assert!(s.apksigner_args().join(" ").contains("--key-pass env:UNI_ANDROID_KEY_PASSWORD"));
    }
}
