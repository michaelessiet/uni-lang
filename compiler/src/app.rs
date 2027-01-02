//! `uni build --app`: a macOS application bundle around the executable, described by the
//! `[app]` table of the project's `uni.toml` (for Android, an APK: `apk.rs`, from the same
//! table and `[app.android]`, which this reads):
//!
//! ```toml
//! [app]
//! name = "Activity"                   # the bundle's and the executable's name
//! id = "dev.example.activity"         # CFBundleIdentifier, Android's application ID
//! version = "1.2.0"                   # by default the [package] version
//! icon = "icon.png"                   # a square PNG, best 1024: AppIcon.icns at every size
//! args = ["--window"]                 # the arguments when the app is opened without any
//!
//! [app.macos]
//! sign = "Developer ID Application: …" # by default ad-hoc, "-"
//! entitlements = "app.entitlements"
//! hardened_runtime = true             # by default when signing with an identity
//! notary_profile = "uni-notary"       # notarytool's keychain profile, for --notarize
//! minimum = "14.0"                    # LSMinimumSystemVersion
//! info = { NSMicrophoneUsageDescription = "…" }   # more Info.plist keys
//! url_schemes = ["activity"]          # CFBundleURLTypes: links the app opens
//! document_types = [                  # CFBundleDocumentTypes: files the app opens
//!     { name = "Markdown", extensions = ["md"], role = "Editor" },
//! ]
//!
//! [app.ios]
//! team = "AB12CD34EF"                 # the Apple team that signs it for a phone (`provision.rs`)
//! info = { NSCameraUsageDescription = "…" }       # more Info.plist keys
//! privacy = "PrivacyInfo.xcprivacy"  # the app's privacy manifest, which the App Store asks for
//! ```
//!
//! The bundle holds `Contents/Info.plist`, `Contents/PkgInfo`, the executable in
//! `Contents/MacOS` under the app's name, and the icon in `Contents/Resources`. The executable is
//! the program itself, not a launcher script: `args` are built into it (`UNI_APP_ARGS` in the
//! runtime's `uni_init`), and are what it is given when the Finder or the Dock opens it with
//! none.
//!
//! On a Mac the bundle is then signed with `codesign` (ad-hoc unless an identity is given), and
//! with `--dmg` put in a disk image with `hdiutil`; `--notarize` sends it to Apple with
//! `notarytool` and staples the ticket to it.

use crate::toml::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The identity `codesign` takes for an ad-hoc signature, which needs no certificate.
pub const AD_HOC: &str = "-";

#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    pub id: String,
    /// Whether `[app] id` gave the id, rather than its default from the name.
    pub id_given: bool,
    pub version: String,
    pub icon: Option<PathBuf>,
    pub args: Vec<String>,
    pub mac: Mac,
    pub android: Android,
    pub ios: Ios,
}

/// The `[app.ios]` table.
#[derive(Debug, Clone, Default)]
pub struct Ios {
    /// The Apple team whose certificate signs the app for a phone, as `AB12CD34EF`; by default
    /// the one team with a development certificate in the keychain (`provision.rs`).
    pub team: Option<String>,
    /// More keys for `Info.plist`, such as why the app wants the camera: iOS ends an app that
    /// asks for it, or for Face ID, without them.
    pub info: Vec<(String, Value)>,
    /// The app's privacy manifest: what it collects, and why it uses the calls Apple asks a
    /// reason for. It goes in the bundle as `PrivacyInfo.xcprivacy`.
    pub privacy: Option<PathBuf>,
}

/// The `[app.android]` table (`src/apk.rs`).
#[derive(Debug, Clone, Default)]
pub struct Android {
    /// Permissions the app asks for, as `android.permission.INTERNET`.
    pub permissions: Vec<String>,
    /// `versionCode`, which a newer version must raise; by default made from `version`.
    pub version_code: Option<u32>,
    /// An adaptive icon's foreground, a square PNG whose middle two thirds are always shown.
    pub icon_foreground: Option<PathBuf>,
    /// An adaptive icon's background colour, as `#1E1E2E`.
    pub icon_background: Option<String>,
    /// The keystore that signs a release, and its key's alias; by default the debug key.
    pub keystore: Option<PathBuf>,
    pub key_alias: Option<String>,
    /// Java classes of the app's own, compiled for Android (a `.dex` file), which its native
    /// code calls.
    pub code: Option<PathBuf>,
    /// Whether Android may copy the app's files to the person's backup, as it does by default.
    pub backup: Option<bool>,
}

/// The `[app.macos]` table.
#[derive(Debug, Clone, Default)]
pub struct Mac {
    pub sign: Option<String>,
    pub entitlements: Option<PathBuf>,
    pub hardened_runtime: Option<bool>,
    pub notary_profile: Option<String>,
    pub minimum: Option<String>,
    /// More keys for `Info.plist`, in the order of the table.
    pub info: Vec<(String, Value)>,
    /// The URL schemes whose links the system opens with the app (`CFBundleURLTypes`).
    pub url_schemes: Vec<String>,
    /// The kinds of file the app opens (`CFBundleDocumentTypes`).
    pub document_types: Vec<DocumentType>,
}

/// A kind of file the app opens, from `[app.macos] document_types`: an entry of
/// `CFBundleDocumentTypes`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DocumentType {
    /// `CFBundleTypeName`, which the Finder shows as the files' kind.
    pub name: String,
    /// The files' extensions, without the dot (`CFBundleTypeExtensions`).
    pub extensions: Vec<String>,
    /// Their uniform type identifiers, as `net.daringfireball.markdown` (`LSItemContentTypes`),
    /// which macOS goes by instead of the extensions when there are any.
    pub types: Vec<String>,
    /// `Editor`, `Viewer`, `Shell` or `None` (`CFBundleTypeRole`).
    pub role: String,
    /// Whether the app is the one to open them: `Owner`, `Default`, `Alternate` or `None`
    /// (`LSHandlerRank`).
    pub rank: Option<String>,
}

/// The roles and ranks a document type takes.
const DOCUMENT_ROLES: &[&str] = &["Editor", "Viewer", "Shell", "None"];
const HANDLER_RANKS: &[&str] = &["Owner", "Default", "Alternate", "None"];

/// What `document_types` is, for its errors.
const DOCUMENT_TYPES_SHAPE: &str = "`document_types` is a list of tables, as in [{ name = \"Markdown\", extensions = [\"md\"], role = \"Editor\" }]";

/// The keys `ios_info_plist` writes itself, which `[app.ios] info` cannot give. The orientations
/// and the launch screen are not among them: an app may have others.
const IOS_PLIST_KEYS: &[&str] = &[
    "CADisableMinimumFrameDurationOnPhone",
    "CFBundleDevelopmentRegion",
    "CFBundleDisplayName",
    "CFBundleExecutable",
    "CFBundleIconName",
    "CFBundleIcons",
    "CFBundleIcons~ipad",
    "CFBundleIdentifier",
    "CFBundleInfoDictionaryVersion",
    "CFBundleName",
    "CFBundlePackageType",
    "CFBundleShortVersionString",
    "CFBundleSupportedPlatforms",
    "CFBundleVersion",
    "LSRequiresIPhoneOS",
    "MinimumOSVersion",
    "UIApplicationSceneManifest",
    "UIDeviceFamily",
];

/// The keys `info_plist` writes itself, which `[app.macos] info` cannot give.
const PLIST_KEYS: &[&str] = &[
    "CFBundleDevelopmentRegion",
    "CFBundleDisplayName",
    "CFBundleExecutable",
    "CFBundleIconFile",
    "CFBundleIdentifier",
    "CFBundleInfoDictionaryVersion",
    "CFBundleName",
    "CFBundlePackageType",
    "CFBundleShortVersionString",
    "CFBundleVersion",
    "LSMinimumSystemVersion",
    "NSHighResolutionCapable",
    "NSPrincipalClass",
];

/// The platforms whose `[app.NAME]` tables are known. macOS's, iOS's and Android's are read,
/// each when building for it; the others are accepted, so that a project can describe them now
/// (docs/proposals/platforms.md).
const PLATFORMS: &[&str] = &["macos", "ios", "android", "windows", "linux"];

/// The app the `uni.toml` in `root` describes, for `platform` (`macos`, `android`); every
/// setting has a default, from `[package]` or from `stem`, the name of the file or folder
/// being built.
pub fn read(root: &Path, stem: &str, platform: &str) -> Result<App, String> {
    let path = root.join("uni.toml");
    let doc = match std::fs::read_to_string(&path) {
        Ok(text) => Some(crate::toml::parse(&text).map_err(|e| format!("{}: {}", path.display(), e))?),
        Err(_) => None,
    };
    let package = doc.as_ref().and_then(|d| d.table("package"));
    let table = doc.as_ref().and_then(|d| d.table("app"));
    let at = |e: String| format!("{}: [app]: {}", path.display(), e);
    let text = |key: &str| -> Result<Option<String>, String> {
        match table.and_then(|t| t.get(key)) {
            None => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s.clone())),
            Some(_) => Err(at(format!("`{}` is a string, in quotes", key))),
        }
    };
    if let Some(t) = table {
        for key in t.keys() {
            if !["name", "id", "version", "icon", "args"].contains(&key.as_str()) {
                return Err(at(format!("unknown setting `{}`; it takes name, id, version, icon and args", key)));
            }
        }
    }
    let package_name = package.and_then(|p| p.get("name")).and_then(|v| v.as_str()).map(|s| s.to_string());
    let name = text("name")?.or(package_name).unwrap_or_else(|| stem.to_string());
    if name.is_empty() || name.starts_with('.') || name.contains('/') || name.contains(':') {
        return Err(at(format!("`{}` cannot name an app: it is a file name, with no `/` or `:`, not starting with `.`", name)));
    }
    // What Apple's bundle identifiers and Android's application IDs both accept (Apple refuses
    // `_`, Android `-`), so that one id serves every platform (docs/proposals/platforms.md).
    let id_given = text("id")?.is_some();
    let id = match text("id")? {
        Some(id) => id,
        None => {
            let part: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            format!("dev.uni.{}", if part.starts_with(|c: char| c.is_ascii_lowercase()) { part } else { format!("app{}", part) })
        }
    };
    let parts: Vec<&str> = id.split('.').collect();
    if parts.len() < 2 || !parts.iter().all(|p| p.starts_with(|c: char| c.is_ascii_alphabetic()) && p.chars().all(|c| c.is_ascii_alphanumeric())) {
        return Err(at(format!("`{}` is not an app id: two or more parts with dots, each of letters and digits starting with a letter, as in \"dev.example.activity\"", id)));
    }
    let package_version = package.and_then(|p| p.get("version")).and_then(|v| v.as_str()).map(|s| s.to_string());
    let version = text("version")?.or(package_version).unwrap_or_else(|| "0.1.0".to_string());
    if version.is_empty() || !version.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) || version.split('.').count() > 3 {
        return Err(at(format!("`{}` is not an app version: one to three numbers with dots, as in \"1.2.0\"", version)));
    }
    let icon = text("icon")?.map(|p| root.join(p));
    let args = match table.and_then(|t| t.get("args")) {
        None => vec![],
        Some(Value::Array(items)) => items.iter().map(|v| v.as_str().map(|s| s.to_string()).ok_or_else(|| at("`args` is a list of strings, as in [\"--window\"]".into()))).collect::<Result<_, _>>()?,
        Some(_) => return Err(at("`args` is a list of strings, as in [\"--window\"]".into())),
    };
    if let Some(d) = &doc {
        for t in d.tables.keys() {
            if let Some(platform) = t.strip_prefix("app.") {
                if !PLATFORMS.contains(&platform) {
                    return Err(format!("{}: [{}]: `{}` is not a platform; [app.NAME] takes {}", path.display(), t, platform, PLATFORMS.join(", ")));
                }
            }
        }
    }
    // Only the table of the platform being built for is read: a project gains a platform by
    // adding its table, and what is wrong in one does not stop a build for another.
    let table_of = |name: &str| doc.as_ref().and_then(|d| d.table(&format!("app.{}", name))).filter(|_| platform == name);
    let mac = read_mac(root, &path, table_of("macos"))?;
    let android = read_android(root, &path, table_of("android"))?;
    let ios = read_ios(root, &path, table_of("ios"))?;
    Ok(App { name, id, id_given, version, icon, args, mac, android, ios })
}

fn read_mac(root: &Path, path: &Path, table: Option<&std::collections::BTreeMap<String, Value>>) -> Result<Mac, String> {
    let mut mac = Mac::default();
    let Some(table) = table else { return Ok(mac) };
    let at = |e: String| format!("{}: [app.macos]: {}", path.display(), e);
    for (key, v) in table {
        match (key.as_str(), v) {
            ("sign", Value::Str(s)) if !s.is_empty() => mac.sign = Some(s.clone()),
            ("entitlements", Value::Str(s)) => {
                let p = root.join(s);
                if !p.is_file() {
                    return Err(at(format!("the entitlements file {} is not there", p.display())));
                }
                mac.entitlements = Some(p);
            }
            ("hardened_runtime", Value::Bool(b)) => mac.hardened_runtime = Some(*b),
            ("notary_profile", Value::Str(s)) if !s.is_empty() => mac.notary_profile = Some(s.clone()),
            ("minimum", Value::Str(s)) => {
                if !s.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) || s.split('.').count() > 3 {
                    return Err(at(format!("`{}` is not a macOS version: numbers with dots, as in \"14.0\"", s)));
                }
                mac.minimum = Some(s.clone());
            }
            ("info", Value::Table(t)) => {
                for (k, v) in t {
                    if PLIST_KEYS.contains(&k.as_str()) {
                        return Err(at(format!("`info` cannot set `{}`, which [app] sets", k)));
                    }
                    plist_value(v).map_err(|e| at(format!("`info.{}`: {}", k, e)))?;
                    mac.info.push((k.clone(), v.clone()));
                }
            }
            ("url_schemes", Value::Array(items)) => {
                for item in items {
                    let Some(scheme) = item.as_str() else { return Err(at("`url_schemes` is a list of strings, as in [\"activity\"]".into())) };
                    // RFC 3986: a letter, then letters, digits, `+`, `-` and `.`.
                    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
                        return Err(at(format!("`{}` is not a URL scheme: a letter, then letters, digits, `+`, `-` and `.`, as in \"activity\" for activity://…", scheme)));
                    }
                    let scheme = scheme.to_ascii_lowercase();
                    if !mac.url_schemes.contains(&scheme) {
                        mac.url_schemes.push(scheme);
                    }
                }
            }
            ("document_types", Value::Array(items)) => {
                for item in items {
                    let Value::Table(t) = item else { return Err(at(DOCUMENT_TYPES_SHAPE.into())) };
                    mac.document_types.push(document_type(t).map_err(|e| at(format!("`document_types`: {}", e)))?);
                }
            }
            ("sign" | "entitlements" | "notary_profile" | "minimum", _) => return Err(at(format!("`{}` is a string, in quotes, not empty", key))),
            ("hardened_runtime", _) => return Err(at("`hardened_runtime` is `true` or `false`".into())),
            ("info", _) => return Err(at("`info` is a table of Info.plist keys, as in { NSMicrophoneUsageDescription = \"…\" }".into())),
            ("url_schemes", _) => return Err(at("`url_schemes` is a list of strings, as in [\"activity\"]".into())),
            ("document_types", _) => return Err(at(DOCUMENT_TYPES_SHAPE.into())),
            _ => return Err(at(format!("unknown setting `{}`; it takes sign, entitlements, hardened_runtime, notary_profile, minimum, info, url_schemes and document_types", key))),
        }
    }
    // What a setting of its own writes, `info` cannot write too.
    for (key, setting, given) in [("CFBundleURLTypes", "url_schemes", !mac.url_schemes.is_empty()), ("CFBundleDocumentTypes", "document_types", !mac.document_types.is_empty())] {
        if given && mac.info.iter().any(|(k, _)| k == key) {
            return Err(at(format!("`info` cannot set `{}`, which `{}` sets", key, setting)));
        }
    }
    Ok(mac)
}

/// An entry of `[app.macos] document_types`.
fn document_type(t: &std::collections::BTreeMap<String, Value>) -> Result<DocumentType, String> {
    let mut d = DocumentType { role: "Editor".into(), ..DocumentType::default() };
    let strings = |key: &str, v: &Value| -> Result<Vec<String>, String> {
        let Value::Array(items) = v else { return Err(format!("`{}` is a list of strings", key)) };
        items.iter().map(|i| i.as_str().filter(|s| !s.is_empty()).map(|s| s.to_string()).ok_or_else(|| format!("`{}` is a list of strings, none empty", key))).collect()
    };
    for (key, v) in t {
        match (key.as_str(), v) {
            ("name", Value::Str(s)) if !s.trim().is_empty() => d.name = s.clone(),
            ("extensions", _) => {
                for e in strings(key, v)? {
                    // `.md` is `md`.
                    let e = e.strip_prefix('.').unwrap_or(&e).to_string();
                    if e.is_empty() || e.contains(['/', '.', ' ']) {
                        return Err(format!("`{}` is not an extension: what follows the dot, as in \"md\"", e));
                    }
                    d.extensions.push(e);
                }
            }
            ("types", _) => {
                for u in strings(key, v)? {
                    if !u.contains('.') || !u.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) {
                        return Err(format!("`{}` is not a uniform type identifier, as in \"net.daringfireball.markdown\"", u));
                    }
                    d.types.push(u);
                }
            }
            ("role", Value::Str(s)) if DOCUMENT_ROLES.contains(&s.as_str()) => d.role = s.clone(),
            ("rank", Value::Str(s)) if HANDLER_RANKS.contains(&s.as_str()) => d.rank = Some(s.clone()),
            ("name", _) => return Err("`name` is a string, in quotes, not empty: the kind the Finder shows, as in \"Markdown\"".into()),
            ("role", _) => return Err(format!("`role` is one of {}", DOCUMENT_ROLES.join(", "))),
            ("rank", _) => return Err(format!("`rank` is one of {}", HANDLER_RANKS.join(", "))),
            _ => return Err(format!("unknown setting `{}`; an entry takes name, extensions, types, role and rank", key)),
        }
    }
    if d.name.is_empty() {
        return Err("each entry has a `name`, the kind the Finder shows, as in \"Markdown\"".into());
    }
    if d.extensions.is_empty() && d.types.is_empty() {
        return Err(format!("`{}` has neither `extensions` nor `types`, which say what files it is", d.name));
    }
    Ok(d)
}

fn read_android(root: &Path, path: &Path, table: Option<&std::collections::BTreeMap<String, Value>>) -> Result<Android, String> {
    let mut android = Android::default();
    let Some(table) = table else { return Ok(android) };
    let at = |e: String| format!("{}: [app.android]: {}", path.display(), e);
    for (key, v) in table {
        match (key.as_str(), v) {
            ("permissions", Value::Array(items)) => {
                for item in items {
                    let Some(p) = item.as_str() else { return Err(at("`permissions` is a list of strings, as in [\"android.permission.INTERNET\"]".into())) };
                    // `INTERNET` is short for `android.permission.INTERNET`.
                    let p = if p.contains('.') { p.to_string() } else { format!("android.permission.{}", p) };
                    let parts: Vec<&str> = p.split('.').collect();
                    if parts.iter().any(|x| x.is_empty() || !x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
                        return Err(at(format!("`{}` is not a permission's name, as in \"android.permission.INTERNET\"", p)));
                    }
                    if !android.permissions.contains(&p) {
                        android.permissions.push(p);
                    }
                }
            }
            // Google Play takes version codes up to 2100000000.
            ("version_code", Value::Int(n)) if (1..=2_100_000_000).contains(n) => android.version_code = Some(*n as u32),
            ("icon_foreground", Value::Str(s)) if !s.is_empty() => android.icon_foreground = Some(root.join(s)),
            ("icon_background", Value::Str(s)) => {
                let hex = s.strip_prefix('#').unwrap_or("");
                if !(hex.len() == 6 || hex.len() == 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(at(format!("`{}` is not a colour: `#` and six hex digits, as in \"#1E1E2E\"", s)));
                }
                android.icon_background = Some(s.clone());
            }
            ("keystore", Value::Str(s)) if !s.is_empty() => {
                let p = root.join(s);
                if !p.is_file() {
                    return Err(at(format!("the keystore {} is not there", p.display())));
                }
                android.keystore = Some(p);
            }
            ("key_alias", Value::Str(s)) if !s.is_empty() => android.key_alias = Some(s.clone()),
            ("code", Value::Str(s)) if !s.is_empty() => {
                let p = root.join(s);
                let mut start = [0u8; 4];
                if let Err(e) = std::fs::File::open(&p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut start)) {
                    return Err(at(format!("cannot read `code`, {}: {}", p.display(), e)));
                }
                if &start != b"dex\n" {
                    return Err(at(format!("`code` is Java compiled for Android, a `.dex` file as `d8` writes, which {} is not", p.display())));
                }
                android.code = Some(p);
            }
            ("backup", Value::Bool(b)) => android.backup = Some(*b),
            ("backup", _) => return Err(at("`backup` is true or false".into())),
            ("permissions", _) => return Err(at("`permissions` is a list of strings, as in [\"android.permission.INTERNET\"]".into())),
            ("version_code", _) => return Err(at("`version_code` is a whole number from 1 to 2100000000".into())),
            ("icon_foreground" | "icon_background" | "keystore" | "key_alias" | "code", _) => return Err(at(format!("`{}` is a string, in quotes, not empty", key))),
            _ => return Err(at(format!("unknown setting `{}`; it takes permissions, version_code, icon_foreground, icon_background, keystore, key_alias, code and backup", key))),
        }
    }
    if android.icon_foreground.is_some() != android.icon_background.is_some() {
        return Err(at("an adaptive icon needs both `icon_foreground` and `icon_background`".into()));
    }
    if android.key_alias.is_some() && android.keystore.is_none() {
        return Err(at("`key_alias` names a key in `keystore`, which is not given".into()));
    }
    Ok(android)
}

fn read_ios(root: &Path, path: &Path, table: Option<&std::collections::BTreeMap<String, Value>>) -> Result<Ios, String> {
    let mut ios = Ios::default();
    let Some(table) = table else { return Ok(ios) };
    let at = |e: String| format!("{}: [app.ios]: {}", path.display(), e);
    for (key, v) in table {
        match (key.as_str(), v) {
            // Apple's team ids are ten letters and digits.
            ("team", Value::Str(s)) if s.len() == 10 && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) => ios.team = Some(s.clone()),
            ("info", Value::Table(t)) => {
                for (k, v) in t {
                    if IOS_PLIST_KEYS.contains(&k.as_str()) {
                        return Err(at(format!("`info` cannot set `{}`, which [app] sets", k)));
                    }
                    plist_value(v).map_err(|e| at(format!("`info.{}`: {}", k, e)))?;
                    ios.info.push((k.clone(), v.clone()));
                }
            }
            ("info", _) => return Err(at("`info` is a table of Info.plist keys, as in { NSCameraUsageDescription = \"…\" }".into())),
            ("privacy", Value::Str(s)) => {
                let p = root.join(s);
                let text = std::fs::read_to_string(&p).map_err(|e| at(format!("the privacy manifest {}: {}", p.display(), e)))?;
                if !text.contains("<plist") || !text.contains("</plist>") {
                    return Err(at(format!("the privacy manifest {} is not a property list, as Xcode's \"App Privacy\" file is", p.display())));
                }
                ios.privacy = Some(p);
            }
            ("team", _) => return Err(at("`team` is an Apple team id, ten capital letters and digits, as in \"AB12CD34EF\" (Xcode's Settings, Accounts, shows yours)".into())),
            _ => return Err(at(format!("unknown setting `{}`; it takes team, info and privacy", key))),
        }
    }
    Ok(ios)
}

/// A TOML value as a property list value.
fn plist_value(v: &Value) -> Result<String, String> {
    Ok(match v {
        Value::Str(s) => format!("<string>{}</string>", xml(s)),
        Value::Int(i) => format!("<integer>{}</integer>", i),
        Value::Bool(true) => "<true/>".into(),
        Value::Bool(false) => "<false/>".into(),
        Value::Array(items) => format!("<array>{}</array>", items.iter().map(plist_value).collect::<Result<Vec<_>, _>>()?.join("")),
        Value::Table(t) => {
            let mut s = String::from("<dict>");
            for (k, v) in t {
                s.push_str(&format!("<key>{}</key>{}", xml(k), plist_value(v)?));
            }
            s.push_str("</dict>");
            s
        }
    })
}

/// `args` as the elements of a C array of strings, for `-DUNI_APP_ARGS=...`.
pub fn c_strings(args: &[String]) -> String {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        for b in a.bytes() {
            match b {
                b'"' => out.push_str("\\\""),
                b'\\' => out.push_str("\\\\"),
                // Octal, three digits, so that a digit after it is not taken in.
                b if !(0x20..0x7f).contains(&b) => out.push_str(&format!("\\{:03o}", b)),
                b => out.push(b as char),
            }
        }
        out.push('"');
    }
    out
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The bundle's `Info.plist`.
pub fn info_plist(app: &App, with_icon: bool) -> String {
    let mut entries: Vec<(&str, String)> = vec![
        ("CFBundleDevelopmentRegion", "<string>en</string>".into()),
        ("CFBundleDisplayName", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundleExecutable", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundleIdentifier", format!("<string>{}</string>", xml(&app.id))),
        ("CFBundleInfoDictionaryVersion", "<string>6.0</string>".into()),
        ("CFBundleName", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundlePackageType", "<string>APPL</string>".into()),
        ("CFBundleShortVersionString", format!("<string>{}</string>", xml(&app.version))),
        ("CFBundleVersion", format!("<string>{}</string>", xml(&app.version))),
        ("NSHighResolutionCapable", "<true/>".into()),
        ("NSPrincipalClass", "<string>NSApplication</string>".into()),
    ];
    if with_icon {
        entries.push(("CFBundleIconFile", "<string>AppIcon</string>".into()));
    }
    if let Some(m) = &app.mac.minimum {
        entries.push(("LSMinimumSystemVersion", format!("<string>{}</string>", xml(m))));
    }
    if !app.mac.url_schemes.is_empty() {
        let schemes = Value::Array(app.mac.url_schemes.iter().map(|s| Value::Str(s.clone())).collect());
        let url_type = Value::Table([("CFBundleURLName".to_string(), Value::Str(app.id.clone())), ("CFBundleURLSchemes".to_string(), schemes)].into());
        entries.push(("CFBundleURLTypes", plist_value(&Value::Array(vec![url_type])).unwrap_or_default()));
    }
    if !app.mac.document_types.is_empty() {
        let list = |items: &[String]| Value::Array(items.iter().map(|s| Value::Str(s.clone())).collect());
        let mut types = vec![];
        for d in &app.mac.document_types {
            let mut t = std::collections::BTreeMap::new();
            t.insert("CFBundleTypeName".to_string(), Value::Str(d.name.clone()));
            t.insert("CFBundleTypeRole".to_string(), Value::Str(d.role.clone()));
            if !d.extensions.is_empty() {
                t.insert("CFBundleTypeExtensions".to_string(), list(&d.extensions));
            }
            if !d.types.is_empty() {
                t.insert("LSItemContentTypes".to_string(), list(&d.types));
            }
            if let Some(rank) = &d.rank {
                t.insert("LSHandlerRank".to_string(), Value::Str(rank.clone()));
            }
            types.push(Value::Table(t));
        }
        entries.push(("CFBundleDocumentTypes", plist_value(&Value::Array(types)).unwrap_or_default()));
    }
    for (k, v) in &app.mac.info {
        entries.push((k.as_str(), plist_value(v).unwrap_or_default()));
    }
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
    for (k, v) in entries {
        s.push_str(&format!("\t<key>{}</key>\n\t{}\n", xml(k), v));
    }
    s.push_str("</dict>\n</plist>\n");
    s
}

/// The entitlements an app for iOS's simulator is linked with, in its `__TEXT,__entitlements`
/// section as Xcode puts them: the simulator reads them there, and its Keychain refuses an app
/// without them (errSecMissingEntitlement). They are not in the signature, which stays ad hoc:
/// the simulator won't open an ad-hoc app that claims them there.
pub fn ios_simulated_entitlements(id: &str) -> String {
    let id = xml(id);
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>application-identifier</key>\n\t<string>{id}</string>\n\t<key>keychain-access-groups</key>\n\t<array>\n\t\t<string>{id}</string>\n\t</array>\n</dict>\n</plist>\n")
}

/// The `Info.plist` of an iOS app (a flat bundle: the executable and this beside it), for a
/// device or for the simulator. UIKit makes the app's scene itself from the scene
/// configuration, and `CADisableMinimumFrameDurationOnPhone` lets an iPhone with ProMotion
/// draw it at 120 frames a second rather than 60, as the host's display link asks while
/// something moves.
pub fn ios_info_plist(app: &App, simulator: bool, icon: IosIcon) -> String {
    let scenes = "<dict>\n\t\t<key>UIApplicationSupportsMultipleScenes</key>\n\t\t<false/>\n\t\t<key>UISceneConfigurations</key>\n\t\t<dict>\n\t\t\t<key>UIWindowSceneSessionRoleApplication</key>\n\t\t\t<array>\n\t\t\t\t<dict>\n\t\t\t\t\t<key>UISceneConfigurationName</key>\n\t\t\t\t\t<string>Default</string>\n\t\t\t\t</dict>\n\t\t\t</array>\n\t\t</dict>\n\t</dict>";
    let mut entries: Vec<(&str, String)> = vec![
        ("CADisableMinimumFrameDurationOnPhone", "<true/>".into()),
        ("CFBundleDevelopmentRegion", "<string>en</string>".into()),
        ("CFBundleDisplayName", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundleExecutable", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundleIdentifier", format!("<string>{}</string>", xml(&app.id))),
        ("CFBundleInfoDictionaryVersion", "<string>6.0</string>".into()),
        ("CFBundleName", format!("<string>{}</string>", xml(&app.name))),
        ("CFBundlePackageType", "<string>APPL</string>".into()),
        ("CFBundleShortVersionString", format!("<string>{}</string>", xml(&app.version))),
        ("CFBundleSupportedPlatforms", format!("<array>\n\t\t<string>{}</string>\n\t</array>", if simulator { "iPhoneSimulator" } else { "iPhoneOS" })),
        ("CFBundleVersion", format!("<string>{}</string>", xml(&app.version))),
        ("LSRequiresIPhoneOS", "<true/>".into()),
        ("MinimumOSVersion", format!("<string>{}</string>", crate::toolchain::IOS_VERSION)),
        ("UIApplicationSceneManifest", scenes.into()),
        ("UIDeviceFamily", "<array>\n\t\t<integer>1</integer>\n\t\t<integer>2</integer>\n\t</array>".into()),
        ("UILaunchScreen", "<dict/>".into()),
        ("UISupportedInterfaceOrientations", "<array>\n\t\t<string>UIInterfaceOrientationPortrait</string>\n\t\t<string>UIInterfaceOrientationLandscapeLeft</string>\n\t\t<string>UIInterfaceOrientationLandscapeRight</string>\n\t</array>".into()),
    ];
    if icon != IosIcon::None {
        if icon == IosIcon::Catalogue {
            entries.push(("CFBundleIconName", format!("<string>{}</string>", ICON_NAME)));
        }
        // The files by their names for iOS itself, and the name in the catalogue for the App Store.
        let named = if icon == IosIcon::Catalogue { format!("\n\t\t\t<key>CFBundleIconName</key>\n\t\t\t<string>{}</string>", ICON_NAME) } else { String::new() };
        let icons = |names: &str| format!("<dict>\n\t\t<key>CFBundlePrimaryIcon</key>\n\t\t<dict>\n\t\t\t<key>CFBundleIconFiles</key>\n\t\t\t<array>{}</array>{}\n\t\t</dict>\n\t</dict>", names, named);
        entries.push(("CFBundleIcons", icons("<string>AppIcon60x60</string>")));
        entries.push(("CFBundleIcons~ipad", icons("<string>AppIcon60x60</string><string>AppIcon76x76</string><string>AppIcon83.5x83.5</string>")));
    }
    for (k, v) in &app.ios.info {
        entries.retain(|(name, _)| name != k);
        entries.push((k.as_str(), plist_value(v).unwrap_or_default()));
    }
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
    for (k, v) in entries {
        s.push_str(&format!("\t<key>{}</key>\n\t{}\n", xml(k), v));
    }
    s.push_str("</dict>\n</plist>\n");
    s
}

/// How an iOS app holds its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IosIcon {
    None,
    /// As files beside the executable, which is all iOS needs.
    Files,
    /// In an asset catalogue too, which the App Store asks for.
    Catalogue,
}

/// The icon's name in the asset catalogue.
const ICON_NAME: &str = "AppIcon";

/// An iOS app's icon as files beside the executable, each its name and its size in pixels: the
/// Home Screen's on an iPhone, at two and three pixels a point, and on an iPad and an iPad Pro.
/// UIKit finds them by the names `ios_info_plist` gives (`CFBundleIconFiles`), with the scale and
/// the device after them, and makes the smaller ones of Settings and Spotlight from them.
pub const IOS_ICONS: &[(&str, u32)] = &[("AppIcon60x60@2x.png", 120), ("AppIcon60x60@3x.png", 180), ("AppIcon76x76@2x~ipad.png", 152), ("AppIcon83.5x83.5@2x~ipad.png", 167)];

/// The files of an iOS app's icon, if it has one: each its name in the bundle and its PNG. The
/// image is square, at least as large as the largest of them.
pub fn ios_icon(app: &App) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let Some(img) = ios_icon_image(app)? else { return Ok(vec![]) };
    Ok(IOS_ICONS.iter().map(|&(name, size)| (name, crate::png::encode_opaque(&crate::png::resize(&img, size, size)))).collect())
}

/// The image of an iOS app's icon.
fn ios_icon_image(app: &App) -> Result<Option<crate::png::Image>, String> {
    let Some(path) = &app.icon else { return Ok(None) };
    let png = std::fs::read(path).map_err(|e| format!("cannot read the icon {}: {}", path.display(), e))?;
    let img = crate::png::decode(&png).map_err(|e| format!("the icon {}: {}", path.display(), e))?;
    let least = IOS_ICONS.iter().map(|i| i.1).max().unwrap_or(0);
    if img.width != img.height || img.width < least {
        return Err(format!("the icon {}: it is {} by {} pixels; an iOS app's icon is square, at least {} by {}, best 1024 by 1024", path.display(), img.width, img.height, least, least));
    }
    Ok(Some(img))
}

/// The asset catalogue (`Assets.car`) of an iOS app's icon, made by Xcode's `actool`, or none
/// without an icon. An upload to the App Store is refused without one. It is the same for the
/// simulator and a phone, and kept in the build cache under the image's own hash.
pub fn ios_catalogue(app: &App) -> Result<Option<Vec<u8>>, String> {
    let Some(img) = ios_icon_image(app)? else { return Ok(None) };
    let icon = crate::png::encode_opaque(&if img.width == 1024 { img } else { crate::png::resize(&img, 1024, 1024) });
    let text: String = icon.iter().map(|b| *b as char).collect();
    let kept = crate::cache::dir().join("ios-icons").join(format!("{}.car", crate::cache::hash(&["1", crate::toolchain::IOS_VERSION, &text])));
    if crate::cache::enabled() {
        if let Ok(car) = std::fs::read(&kept) {
            return Ok(Some(car));
        }
    }
    let dir = std::env::temp_dir().join(format!("uni-ios-icon-{}-{}", std::process::id(), crate::cache::hash(&[&text])));
    let made = actool(&dir, &icon);
    let _ = std::fs::remove_dir_all(&dir);
    let car = made?;
    if crate::cache::enabled() {
        // Under another name first: a build beside this one reads all of it or none.
        let part = kept.with_extension(format!("tmp{}", std::process::id()));
        let _ = std::fs::create_dir_all(kept.parent().unwrap_or(Path::new("."))).and_then(|_| std::fs::write(&part, &car)).and_then(|_| std::fs::rename(&part, &kept));
    }
    Ok(Some(car))
}

/// Compiles a catalogue of one icon in `dir`, and reads it.
fn actool(dir: &Path, icon: &[u8]) -> Result<Vec<u8>, String> {
    let assets = dir.join("Assets.xcassets");
    let set = assets.join(format!("{}.appiconset", ICON_NAME));
    let out = dir.join("out");
    let info = "\"info\":{\"author\":\"xcode\",\"version\":1}";
    let wrote = std::fs::create_dir_all(&set)
        .and_then(|_| std::fs::create_dir_all(&out))
        .and_then(|_| std::fs::write(assets.join("Contents.json"), format!("{{{}}}", info)))
        .and_then(|_| std::fs::write(set.join("Contents.json"), format!("{{\"images\":[{{\"filename\":\"icon.png\",\"idiom\":\"universal\",\"platform\":\"ios\",\"size\":\"1024x1024\"}}],{}}}", info)))
        .and_then(|_| std::fs::write(set.join("icon.png"), icon));
    wrote.map_err(|e| format!("cannot write {}: {}", dir.display(), e))?;
    let mut args: Vec<String> = ["actool", "--compile"].map(String::from).to_vec();
    args.push(out.display().to_string());
    args.extend(["--platform", "iphoneos", "--minimum-deployment-target", crate::toolchain::IOS_VERSION, "--target-device", "iphone", "--target-device", "ipad"].map(String::from));
    args.extend(["--app-icon", ICON_NAME, "--output-format", "human-readable-text", "--errors", "--output-partial-info-plist"].map(String::from));
    args.push(dir.join("partial.plist").display().to_string());
    args.push(assets.display().to_string());
    let said = run("xcrun", &args)?;
    std::fs::read(out.join("Assets.car")).map_err(|_| format!("Xcode's actool made no catalogue of the icon:\n{}", said.trim()))
}

/// Whether the icon has parts that are not opaque: the Home Screen shows them black.
pub fn ios_icon_is_clear(app: &App) -> bool {
    matches!(ios_icon_image(app), Ok(Some(img)) if img.rgba.chunks_exact(4).any(|p| p[3] < 255))
}

/// The images of an `.icns` file: each type, and its size in pixels. A type ending in `@2x`
/// in Apple's names (`ic11` is 16 points at 2x) is a size twice the points it is shown at.
const ICNS_SIZES: &[(&[u8; 4], u32)] = &[
    (b"icp4", 16),
    (b"icp5", 32),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];

/// The icon of an app, ready for its bundle.
pub struct Icon {
    /// `AppIcon.icns`.
    pub icns: Vec<u8>,
    /// The width and height of the image it was made from.
    pub size: u32,
}

/// Reads and resizes the app's icon, if it has one; done before the program is built, so that
/// a wrong icon is said first.
pub fn icon(app: &App) -> Result<Option<Icon>, String> {
    let Some(path) = &app.icon else { return Ok(None) };
    let png = std::fs::read(path).map_err(|e| format!("cannot read the icon {}: {}", path.display(), e))?;
    let (icns, size) = icns(&png).map_err(|e| format!("the icon {}: {}", path.display(), e))?;
    Ok(Some(Icon { icns, size }))
}

/// An `.icns` file holding the image at every size macOS shows an app's icon at, from 16 to
/// 1024 pixels, each a PNG: those larger than the image are left out, and macOS scales its
/// largest up for them. The image is square, at least 16 pixels; the file it came from is
/// used as it is at its own size. Gives the file and the image's size.
pub fn icns(png: &[u8]) -> Result<(Vec<u8>, u32), String> {
    let img = crate::png::decode(png)?;
    if img.width != img.height {
        return Err(format!("it is {} by {} pixels; an icon is square, best 1024 by 1024", img.width, img.height));
    }
    if img.width < 16 {
        return Err(format!("it is {} by {} pixels; an icon is at least 16 by 16, best 1024 by 1024", img.width, img.height));
    }
    let mut made: Vec<(u32, Vec<u8>)> = vec![];
    let mut entries: Vec<u8> = vec![];
    for &(kind, size) in ICNS_SIZES {
        if size > img.width {
            continue;
        }
        if !made.iter().any(|m| m.0 == size) {
            let data = if size == img.width { png.to_vec() } else { crate::png::encode(&crate::png::resize(&img, size, size)) };
            made.push((size, data));
        }
        let data = &made.iter().find(|m| m.0 == size).unwrap().1;
        entries.extend_from_slice(kind);
        entries.extend_from_slice(&((8 + data.len()) as u32).to_be_bytes());
        entries.extend_from_slice(data);
    }
    let mut out = Vec::with_capacity(8 + entries.len());
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&((8 + entries.len()) as u32).to_be_bytes());
    out.extend_from_slice(&entries);
    Ok((out, img.width))
}

/// Where the executable goes in the bundle at `out`.
pub fn executable(app: &App, out: &Path) -> PathBuf {
    out.join("Contents").join("MacOS").join(&app.name)
}

/// Clears the way for the executable at `executable(app, out)`: anything else in
/// `Contents/MacOS` goes. That is an executable of an earlier name, which nothing would start,
/// or one whose name differs from the app's only in case: on macOS the same file, which would
/// keep the old name if it were written over. (Debug information goes beside the bundle,
/// `move_debug_info`.)
pub fn prepare(app: &App, out: &Path) {
    if let Ok(entries) = std::fs::read_dir(out.join("Contents").join("MacOS")) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name != app.name {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
}

/// Writes the bundle's files around its executable, which is already at `executable(app, out)`.
pub fn finish(app: &App, out: &Path, icon: Option<&Icon>) -> Result<(), String> {
    let contents = out.join("Contents");
    // The signature of an earlier build no longer matches; `sign` makes a new one.
    let _ = std::fs::remove_dir_all(contents.join("_CodeSignature"));
    let write = |p: PathBuf, data: &[u8]| std::fs::write(&p, data).map_err(|e| format!("cannot write {}: {}", p.display(), e));
    let resources = contents.join("Resources");
    let icon_file = resources.join("AppIcon.icns");
    let _ = std::fs::remove_file(&icon_file);
    if let Some(icon) = icon {
        std::fs::create_dir_all(&resources).map_err(|e| format!("cannot write {}: {}", resources.display(), e))?;
        write(icon_file, &icon.icns)?;
    }
    write(contents.join("Info.plist"), info_plist(app, icon.is_some()).as_bytes())?;
    write(contents.join("PkgInfo"), b"APPL????")?;
    Ok(())
}

/// The debug information of a `-g` build goes beside the bundle, as `NAME.app.dSYM`: inside
/// `Contents/MacOS` it would be code the signature does not cover.
pub fn move_debug_info(app: &App, out: &Path) {
    let from = out.join("Contents").join("MacOS").join(format!("{}.dSYM", app.name));
    if from.is_dir() {
        let mut to = out.as_os_str().to_owned();
        to.push(".dSYM");
        let _ = std::fs::remove_dir_all(&to);
        let _ = std::fs::rename(&from, &to);
    }
}

/// How the bundle is signed: the identity (`AD_HOC` or a certificate's name in the keychain),
/// with the hardened runtime or not, and the entitlements.
pub struct Signing {
    pub identity: String,
    pub hardened: bool,
    pub entitlements: Option<PathBuf>,
}

impl Signing {
    /// `--sign IDENTITY`, or `[app.macos] sign`, or ad-hoc. The hardened runtime, which
    /// notarizing requires, is on when there is an identity, unless the table says otherwise.
    pub fn of(app: &App, sign: Option<&str>) -> Signing {
        let identity = sign.map(|s| s.to_string()).or_else(|| app.mac.sign.clone()).unwrap_or_else(|| AD_HOC.to_string());
        let hardened = app.mac.hardened_runtime.unwrap_or(identity != AD_HOC);
        Signing { identity, hardened, entitlements: app.mac.entitlements.clone() }
    }

    pub fn ad_hoc(&self) -> bool {
        self.identity == AD_HOC
    }

    /// `codesign`'s arguments for `path`.
    pub fn codesign_args(&self, path: &Path) -> Vec<String> {
        let mut args: Vec<String> = vec!["--force".into(), "--sign".into(), self.identity.clone()];
        if self.hardened {
            args.extend(["--options".into(), "runtime".into()]);
        }
        // A secure timestamp, which notarizing requires, needs Apple's server: not for ad-hoc.
        if !self.ad_hoc() {
            args.push("--timestamp".into());
        }
        if let Some(e) = &self.entitlements {
            args.extend(["--entitlements".into(), e.display().to_string()]);
        }
        args.push(path.display().to_string());
        args
    }
}

/// Runs a tool and gives its standard output, or what went wrong with what it said.
fn run(tool: &str, args: &[String]) -> Result<String, String> {
    let out = Command::new(tool).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("cannot run `{}`: it comes with Xcode's command-line tools (`xcode-select --install`)", tool)
        } else {
            format!("cannot run `{}`: {}", tool, e)
        }
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        return Ok(stdout);
    }
    let said = format!("{}{}", String::from_utf8_lossy(&out.stderr).trim(), if stdout.trim().is_empty() { String::new() } else { format!("\n{}", stdout.trim()) });
    Err(format!("`{} {}` failed:\n{}", tool, args.first().map(|s| s.as_str()).unwrap_or(""), said.trim()))
}

/// Signs `path`, a bundle or a disk image, and checks the signature.
pub fn sign(signing: &Signing, path: &Path) -> Result<(), String> {
    run("codesign", &signing.codesign_args(path))?;
    run("codesign", &["--verify".into(), "--strict".into(), path.display().to_string()])?;
    Ok(())
}

/// Where `--dmg` puts the disk image of the bundle at `out`: beside it, `NAME.dmg`.
pub fn dmg_path(out: &Path) -> PathBuf {
    out.with_extension("dmg")
}

/// `hdiutil`'s arguments for a compressed disk image of the folder `staging`.
pub fn hdiutil_args(app: &App, staging: &Path, dmg: &Path) -> Vec<String> {
    ["create", "-volname", &app.name, "-srcfolder", &staging.display().to_string(), "-ov", "-format", "UDZO", &dmg.display().to_string()].iter().map(|s| s.to_string()).collect()
}

/// A disk image holding the bundle and a link to `/Applications` to drag it to.
pub fn make_dmg(app: &App, out: &Path) -> Result<PathBuf, String> {
    let staging = std::env::temp_dir().join(format!("uni-dmg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("cannot write {}: {}", staging.display(), e))?;
    let result = (|| {
        let name = out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // `ditto` copies a bundle with its signature, extended attributes and links as they are.
        run("ditto", &[out.display().to_string(), staging.join(&name).display().to_string()])?;
        #[cfg(unix)]
        std::os::unix::fs::symlink("/Applications", staging.join("Applications")).map_err(|e| format!("cannot write {}: {}", staging.display(), e))?;
        let dmg = dmg_path(out);
        // `hdiutil create` fails now and then with "Resource busy" or "Resource temporarily
        // unavailable" while the system indexes the new volume; a later try works.
        let mut tries = 0;
        loop {
            match run("hdiutil", &hdiutil_args(app, &staging, &dmg)) {
                Ok(_) => return Ok(dmg),
                Err(e) if tries < 2 && (e.contains("busy") || e.contains("temporarily unavailable")) => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
                Err(e) => return Err(e),
            }
        }
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// How `notarytool` signs in: a keychain profile (`xcrun notarytool store-credentials`), or an
/// App Store Connect API key, as on a CI machine.
#[derive(Debug, PartialEq)]
pub enum NotaryAuth {
    Profile(String),
    Key { key: String, id: String, issuer: String },
}

impl NotaryAuth {
    /// `[app.macos] notary_profile`, or `UNI_NOTARY_PROFILE`, or the key in `UNI_NOTARY_KEY`
    /// (the `.p8` file), `UNI_NOTARY_KEY_ID` and `UNI_NOTARY_ISSUER`.
    pub fn find(app: &App, env: impl Fn(&str) -> Option<String>) -> Result<NotaryAuth, String> {
        if let Some(p) = app.mac.notary_profile.clone().or_else(|| env("UNI_NOTARY_PROFILE")) {
            return Ok(NotaryAuth::Profile(p));
        }
        match (env("UNI_NOTARY_KEY"), env("UNI_NOTARY_KEY_ID"), env("UNI_NOTARY_ISSUER")) {
            (Some(key), Some(id), Some(issuer)) => Ok(NotaryAuth::Key { key, id, issuer }),
            (None, None, None) => Err("`--notarize` needs notarytool's credentials: store them once with `xcrun notarytool store-credentials NAME` and give NAME as `[app.macos] notary_profile` or `UNI_NOTARY_PROFILE`, or set UNI_NOTARY_KEY, UNI_NOTARY_KEY_ID and UNI_NOTARY_ISSUER to an App Store Connect API key".into()),
            _ => Err("an App Store Connect API key for `--notarize` needs all of UNI_NOTARY_KEY (the .p8 file), UNI_NOTARY_KEY_ID and UNI_NOTARY_ISSUER".into()),
        }
    }

    fn args(&self) -> Vec<String> {
        match self {
            NotaryAuth::Profile(p) => vec!["--keychain-profile".into(), p.clone()],
            NotaryAuth::Key { key, id, issuer } => vec!["--key".into(), key.clone(), "--key-id".into(), id.clone(), "--issuer".into(), issuer.clone()],
        }
    }
}

/// `notarytool submit`'s arguments: it waits for Apple's answer and gives it as JSON.
pub fn notary_args(file: &Path, auth: &NotaryAuth) -> Vec<String> {
    let mut args: Vec<String> = vec!["notarytool".into(), "submit".into(), file.display().to_string()];
    args.extend(auth.args());
    args.extend(["--wait".into(), "--output-format".into(), "json".into()]);
    args
}

/// Reads `notarytool submit`'s answer: `Ok` when Apple accepted the file.
pub fn notary_result(json: &str, auth: &NotaryAuth) -> Result<(), String> {
    let j = crate::json::parse(json).ok_or_else(|| format!("notarytool's answer is not JSON: {}", json.trim()))?;
    let status = j.get("status").str().unwrap_or("");
    if status == "Accepted" {
        return Ok(());
    }
    let id = j.get("id").str().unwrap_or("ID");
    Err(format!("Apple did not notarize the app ({}); its reasons: xcrun notarytool log {} {}", if status.is_empty() { "no status" } else { status }, id, auth.args().join(" ")))
}

/// Sends `file` (a disk image, or a zip of the bundle) to Apple and waits for the answer.
pub fn notarize(out: &Path, dmg: Option<&Path>, auth: &NotaryAuth) -> Result<(), String> {
    let zip = std::env::temp_dir().join(format!("uni-notarize-{}.zip", std::process::id()));
    let file = match dmg {
        Some(d) => d.to_path_buf(),
        None => {
            run("ditto", &["-c".into(), "-k".into(), "--keepParent".into(), out.display().to_string(), zip.display().to_string()])?;
            zip.clone()
        }
    };
    // `--wait` exits with 0 whatever Apple decided; the JSON says.
    let answer = run("xcrun", &notary_args(&file, auth));
    let _ = std::fs::remove_file(&zip);
    notary_result(&answer?, auth)?;
    // The ticket goes on the bundle and the disk image, so that they open without asking
    // Apple's servers.
    run("xcrun", &["stapler".into(), "staple".into(), out.display().to_string()])?;
    if let Some(d) = dmg {
        run("xcrun", &["stapler".into(), "staple".into(), d.display().to_string()])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App { name: "Activity & Co".into(), id: "dev.example.activity".into(), version: "1.2.0".into(), id_given: true, icon: None, args: vec![], mac: Mac::default(), android: Android::default(), ios: Ios::default() }
    }

    #[test]
    fn plist_names_the_app() {
        let p = info_plist(&app(), true);
        assert!(p.contains("<key>CFBundleExecutable</key>\n\t<string>Activity &amp; Co</string>"), "{}", p);
        assert!(p.contains("<key>CFBundleIdentifier</key>\n\t<string>dev.example.activity</string>"));
        assert!(p.contains("<key>CFBundleShortVersionString</key>\n\t<string>1.2.0</string>"));
        assert!(p.contains("<key>CFBundleIconFile</key>\n\t<string>AppIcon</string>"));
        assert!(!info_plist(&app(), false).contains("CFBundleIconFile"));
    }

    #[test]
    fn ios_plist_asks_for_120_hz() {
        let p = ios_info_plist(&app(), true, IosIcon::None);
        assert!(p.contains("<key>CADisableMinimumFrameDurationOnPhone</key>\n\t<true/>"), "{}", p);
        assert!(p.contains("<key>CFBundleExecutable</key>\n\t<string>Activity &amp; Co</string>"));
        assert!(p.contains("<key>CFBundleIdentifier</key>\n\t<string>dev.example.activity</string>"));
        assert!(p.contains("<string>iPhoneSimulator</string>") && !p.contains("iPhoneOS"));
        assert!(p.contains("<key>UISceneConfigurationName</key>\n\t\t\t\t\t<string>Default</string>"));
        assert!(p.contains("<key>MinimumOSVersion</key>\n\t<string>16.0</string>"));
        assert!(p.contains("<key>UILaunchScreen</key>\n\t<dict/>"));
        assert!(ios_info_plist(&app(), false, IosIcon::None).contains("<string>iPhoneOS</string>"));
        assert_eq!(p.matches("<dict>").count(), p.matches("</dict>").count());
        assert_eq!(p.matches("<array>").count(), p.matches("</array>").count());
    }

    #[test]
    fn ios_plist_takes_more_keys_and_an_icon() {
        let mut a = app();
        a.ios.info = vec![
            ("NSCameraUsageDescription".into(), Value::Str("To read the code on your Mac".into())),
            ("UISupportedInterfaceOrientations".into(), Value::Array(vec![Value::Str("UIInterfaceOrientationPortrait".into())])),
        ];
        let p = ios_info_plist(&a, false, IosIcon::Catalogue);
        assert!(p.contains("<key>NSCameraUsageDescription</key>\n\t<string>To read the code on your Mac</string>"), "{}", p);
        // One of the program's own takes the place of the one every app gets.
        assert_eq!(p.matches("<key>UISupportedInterfaceOrientations</key>").count(), 1);
        assert!(!p.contains("LandscapeLeft"));
        assert!(p.contains("<key>CFBundleIcons</key>") && p.contains("<string>AppIcon60x60</string>"));
        assert_eq!(p.matches("<key>CFBundleIconName</key>").count(), 3);
        assert!(!ios_info_plist(&app(), false, IosIcon::None).contains("CFBundleIcon"));
        assert!(!ios_info_plist(&app(), false, IosIcon::Files).contains("CFBundleIconName"));
        assert_eq!(p.matches("<dict>").count(), p.matches("</dict>").count());
        // The keys it writes itself are those a program is refused.
        for line in p.lines().filter(|l| l.starts_with("\t<key>")) {
            let key = line.trim().trim_start_matches("<key>").trim_end_matches("</key>");
            let free = key.starts_with("NS") || key.starts_with("UILaunch") || key.starts_with("UISupported");
            assert_eq!(IOS_PLIST_KEYS.contains(&key), !free, "{}", key);
        }
    }

    #[test]
    fn ios_table() {
        let dir = std::env::temp_dir().join(format!("uni-app-ios-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("p.xcprivacy"), "<plist version=\"1.0\"><dict/></plist>").unwrap();
        std::fs::write(dir.join("notes.txt"), "none").unwrap();
        let read_with = |table: &str| {
            std::fs::write(dir.join("uni.toml"), format!("[app.ios]\n{}", table)).unwrap();
            read(&dir, "stem", "ios").map(|a| a.ios)
        };
        assert_eq!(read_with("privacy = \"p.xcprivacy\"").unwrap().privacy, Some(dir.join("p.xcprivacy")));
        assert!(read_with("").unwrap().privacy.is_none());
        for (bad, says) in [("privacy = \"missing\"", "the privacy manifest"), ("privacy = \"notes.txt\"", "is not a property list"), ("private = true", "it takes team, info and privacy")] {
            let e = read_with(bad).unwrap_err();
            assert!(e.contains("[app.ios]") && e.contains(says), "{}: {}", bad, e);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ios_icon_has_every_size() {
        let dir = std::env::temp_dir().join(format!("uni-ios-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let square = |n: u32| crate::png::encode(&crate::png::Image { width: n, height: n, rgba: vec![200; (n * n * 4) as usize] });
        let mut a = app();
        assert!(ios_icon(&a).unwrap().is_empty());
        a.icon = Some(dir.join("icon.png"));
        std::fs::write(dir.join("icon.png"), square(256)).unwrap();
        let made = ios_icon(&a).unwrap();
        assert!(ios_icon_is_clear(&a));
        // No transparency channel, which the App Store refuses.
        assert!(made.iter().all(|(_, png)| png[25] == 2 && crate::png::decode(png).unwrap().rgba[..4] == [157, 157, 157, 255]));
        let sizes: Vec<(&str, u32)> = made.iter().map(|(n, png)| (*n, crate::png::decode(png).unwrap().width)).collect();
        assert_eq!(sizes, IOS_ICONS.to_vec());
        std::fs::write(dir.join("icon.png"), square(100)).unwrap();
        assert!(ios_icon(&a).unwrap_err().contains("at least 180 by 180"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn c_strings_are_escaped() {
        assert_eq!(c_strings(&["--window".into(), "a \"b\" \\c".into(), "é".into()]), "\"--window\",\"a \\\"b\\\" \\\\c\",\"\\303\\251\"");
    }

    /// The entries of an `.icns` file: each type, and its PNG.
    fn entries(icns: &[u8]) -> Vec<(String, crate::png::Image)> {
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(u32::from_be_bytes([icns[4], icns[5], icns[6], icns[7]]) as usize, icns.len());
        let mut out = vec![];
        let mut at = 8;
        while at < icns.len() {
            let kind = String::from_utf8_lossy(&icns[at..at + 4]).to_string();
            let len = u32::from_be_bytes([icns[at + 4], icns[at + 5], icns[at + 6], icns[at + 7]]) as usize;
            out.push((kind, crate::png::decode(&icns[at + 8..at + len]).unwrap()));
            at += len;
        }
        out
    }

    fn picture(size: u32) -> crate::png::Image {
        let mut rgba = vec![];
        for y in 0..size {
            for x in 0..size {
                // A blue disc on transparency.
                let (dx, dy) = (x as f64 + 0.5 - size as f64 / 2.0, y as f64 + 0.5 - size as f64 / 2.0);
                let inside = (dx * dx + dy * dy).sqrt() < size as f64 * 0.4;
                rgba.extend_from_slice(if inside { &[30, 100, 240, 255] } else { &[0, 0, 0, 0] });
            }
        }
        crate::png::Image { width: size, height: size, rgba }
    }

    #[test]
    fn icns_has_every_size() {
        let png = crate::png::encode(&picture(1024));
        let (file, size) = icns(&png).unwrap();
        assert_eq!(size, 1024);
        let got = entries(&file);
        let kinds: Vec<(&str, u32)> = got.iter().map(|(k, i)| (k.as_str(), i.width)).collect();
        assert_eq!(kinds, [("icp4", 16), ("icp5", 32), ("ic11", 32), ("ic12", 64), ("ic07", 128), ("ic13", 256), ("ic08", 256), ("ic14", 512), ("ic09", 512), ("ic10", 1024)]);
        // The 1024 is the file as given; the others are the disc, smaller: blue in the middle,
        // clear in the corners, not darkened at the edge.
        assert_eq!(&file[file.len() - png.len()..], &png[..]);
        for (kind, img) in &got {
            let w = img.width as usize;
            let mid = ((w / 2) * w + w / 2) * 4;
            assert_eq!(&img.rgba[mid..mid + 4], &[30, 100, 240, 255], "{}", kind);
            assert_eq!(img.rgba[3], 0, "{}", kind);
            for p in img.rgba.chunks(4).filter(|p| p[3] > 0) {
                assert!((p[2] as i32 - 240).abs() <= 1, "{}: {:?}", kind, p);
            }
        }
        // A smaller image gives the sizes up to its own.
        let (file, size) = icns(&crate::png::encode(&picture(256))).unwrap();
        assert_eq!(size, 256);
        assert_eq!(entries(&file).last().map(|e| (e.0.clone(), e.1.width)), Some(("ic08".to_string(), 256)));
        assert!(icns(&crate::png::encode(&crate::png::resize(&picture(64), 64, 32))).unwrap_err().contains("64 by 32 pixels; an icon is square"));
        assert!(icns(&crate::png::encode(&picture(8))).unwrap_err().contains("at least 16 by 16"));
        assert_eq!(icns(b"GIF89a").unwrap_err(), "it is not a PNG file");
    }

    #[test]
    fn read_has_defaults_and_checks() {
        let dir = std::env::temp_dir().join(format!("uni-app-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read_with = |toml: &str| {
            std::fs::write(dir.join("uni.toml"), toml).unwrap();
            read(&dir, "stem", "macos")
        };
        let a = read_with("").unwrap();
        assert_eq!((a.name.as_str(), a.id.as_str(), a.version.as_str()), ("stem", "dev.uni.stem", "0.1.0"));
        let a = read_with("[package]\nname = \"Lens\"\nversion = \"0.3\"\n[app]\nargs = [\"--window\"]\n").unwrap();
        assert_eq!((a.name.as_str(), a.id.as_str(), a.version.as_str()), ("Lens", "dev.uni.lens", "0.3"));
        assert_eq!(a.args, vec!["--window".to_string()]);
        assert!(read_with("[app]\nicons = \"x.png\"\n").unwrap_err().contains("unknown setting `icons`"));
        assert!(read_with("[app]\nargs = \"--window\"\n").unwrap_err().contains("list of strings"));
        assert!(read_with("[app]\nversion = \"1.2-beta\"\n").unwrap_err().contains("not an app version"));
        assert!(read_with("[app]\nname = \"a/b\"\n").unwrap_err().contains("cannot name an app"));
        for bad in ["dev example", "activity", "dev.my-app", "dev.my_app", "dev.2app"] {
            assert!(read_with(&format!("[app]\nid = \"{}\"\n", bad)).unwrap_err().contains("not an app id"), "{}", bad);
        }
        assert_eq!(read_with("[app]\nname = \"29 Activity!\"\n").unwrap().id, "dev.uni.app29activity");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_table() {
        let dir = std::env::temp_dir().join(format!("uni-app-android-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("release.jks"), "").unwrap();
        let read_with = |table: &str| {
            std::fs::write(dir.join("uni.toml"), format!("[app.android]\n{}", table)).unwrap();
            read(&dir, "stem", "android").map(|a| a.android)
        };
        let a = read_with("permissions = [\"INTERNET\", \"android.permission.CAMERA\", \"INTERNET\"]\nversion_code = 12\nicon_foreground = \"fg.png\"\nicon_background = \"#1e1e2e\"\nkeystore = \"release.jks\"\nkey_alias = \"upload\"\n").unwrap();
        assert_eq!(a.permissions, vec!["android.permission.INTERNET".to_string(), "android.permission.CAMERA".to_string()]);
        assert_eq!((a.version_code, a.icon_foreground, a.icon_background.as_deref()), (Some(12), Some(dir.join("fg.png")), Some("#1e1e2e")));
        assert_eq!((a.keystore, a.key_alias.as_deref()), (Some(dir.join("release.jks")), Some("upload")));
        for (bad, says) in [
            ("code = \"missing.dex\"", "cannot read `code`"),
            ("code = \"fg.png\"", "cannot read `code`"),
            ("backup = 1", "true or false"),
            ("permissions = \"INTERNET\"", "is a list of strings"),
            ("permissions = [\"android..X\"]", "not a permission's name"),
            ("version_code = 0", "from 1 to 2100000000"),
            ("version_code = \"3\"", "from 1 to 2100000000"),
            ("icon_foreground = \"fg.png\"", "needs both"),
            ("icon_foreground = \"fg.png\"\nicon_background = \"navy\"", "is not a colour"),
            ("keystore = \"missing.jks\"", "is not there"),
            ("key_alias = \"upload\"", "`key_alias` names a key in `keystore`"),
            ("sign = \"x\"", "unknown setting `sign`"),
        ] {
            let e = read_with(bad).unwrap_err();
            assert!(e.contains("[app.android]") && e.contains(says), "{}: {}", bad, e);
        }
        // Not read when building for another platform.
        assert!(read(&dir, "stem", "macos").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_table_reaches_the_plist() {
        let dir = std::env::temp_dir().join(format!("uni-app-mac-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read_with = |toml: &str| {
            std::fs::write(dir.join("uni.toml"), toml).unwrap();
            read(&dir, "stem", "macos")
        };
        std::fs::write(dir.join("app.entitlements"), "<plist/>").unwrap();
        let a = read_with("[app]\nname = \"Lens\"\n[app.macos]\nsign = \"Developer ID Application: A (T)\"\nentitlements = \"app.entitlements\"\nminimum = \"14.0\"\ninfo = { NSMicrophoneUsageDescription = \"To <listen>\", LSUIElement = true }\n[app.android]\nminimum = 29\n").unwrap();
        assert_eq!(a.mac.sign.as_deref(), Some("Developer ID Application: A (T)"));
        let p = info_plist(&a, false);
        assert!(p.contains("<key>LSMinimumSystemVersion</key>\n\t<string>14.0</string>"), "{}", p);
        assert!(p.contains("<key>NSMicrophoneUsageDescription</key>\n\t<string>To &lt;listen&gt;</string>"), "{}", p);
        assert!(p.contains("<key>LSUIElement</key>\n\t<true/>"), "{}", p);
        assert!(read_with("[app.macos]\nsigning = \"x\"\n").unwrap_err().contains("unknown setting `signing`"));
        assert!(read_with("[app.macos]\nentitlements = \"missing.plist\"\n").unwrap_err().contains("is not there"));
        assert!(read_with("[app.macos]\ninfo = { CFBundleName = \"x\" }\n").unwrap_err().contains("which [app] sets"));
        assert!(read_with("[app.macos]\nminimum = \"fourteen\"\n").unwrap_err().contains("not a macOS version"));
        assert!(read_with("[app.tvos]\nx = 1\n").unwrap_err().contains("is not a platform"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_schemes_and_document_types() {
        let dir = std::env::temp_dir().join(format!("uni-app-types-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read_with = |table: &str| {
            std::fs::write(dir.join("uni.toml"), format!("[app]\nid = \"dev.example.notes\"\n[app.macos]\n{}", table)).unwrap();
            read(&dir, "stem", "macos")
        };
        let a = read_with("url_schemes = [\"notes\", \"Notes-Beta\", \"notes\"]\ndocument_types = [\n    { name = \"Markdown\", extensions = [\"md\", \".markdown\"] },\n    { name = \"Notes Archive\", types = [\"dev.example.notes.archive\"], role = \"Viewer\", rank = \"Owner\" },\n]\n").unwrap();
        assert_eq!(a.mac.url_schemes, ["notes", "notes-beta"]);
        assert_eq!(a.mac.document_types[0], DocumentType { name: "Markdown".into(), extensions: vec!["md".into(), "markdown".into()], types: vec![], role: "Editor".into(), rank: None });
        assert_eq!((a.mac.document_types[1].role.as_str(), a.mac.document_types[1].rank.as_deref()), ("Viewer", Some("Owner")));
        let p = info_plist(&a, false);
        assert!(p.contains("<key>CFBundleURLTypes</key>\n\t<array><dict><key>CFBundleURLName</key><string>dev.example.notes</string><key>CFBundleURLSchemes</key><array><string>notes</string><string>notes-beta</string></array></dict></array>\n"), "{}", p);
        assert!(p.contains("<key>CFBundleDocumentTypes</key>\n\t<array><dict><key>CFBundleTypeExtensions</key><array><string>md</string><string>markdown</string></array><key>CFBundleTypeName</key><string>Markdown</string><key>CFBundleTypeRole</key><string>Editor</string></dict><dict><key>CFBundleTypeName</key><string>Notes Archive</string><key>CFBundleTypeRole</key><string>Viewer</string><key>LSHandlerRank</key><string>Owner</string><key>LSItemContentTypes</key><array><string>dev.example.notes.archive</string></array></dict></array>\n"), "{}", p);
        // The keys stay in order: CFBundleDocumentTypes before CFBundleExecutable.
        assert!(p.find("CFBundleDocumentTypes").unwrap() < p.find("CFBundleExecutable").unwrap());
        // Neither is written when not given.
        let none = info_plist(&read_with("").unwrap(), false);
        assert!(!none.contains("CFBundleURLTypes") && !none.contains("CFBundleDocumentTypes"));
        for (bad, says) in [
            ("url_schemes = \"notes\"", "is a list of strings"),
            ("url_schemes = [\"2notes\"]", "not a URL scheme"),
            ("url_schemes = [\"my app\"]", "not a URL scheme"),
            ("document_types = { name = \"Markdown\" }", "is a list of tables"),
            ("document_types = [\"md\"]", "is a list of tables"),
            ("document_types = [{ extensions = [\"md\"] }]", "has a `name`"),
            ("document_types = [{ name = \"Markdown\" }]", "neither `extensions` nor `types`"),
            ("document_types = [{ name = \"Markdown\", extensions = [\"tar.gz\"] }]", "not an extension"),
            ("document_types = [{ name = \"Markdown\", extensions = \"md\" }]", "`extensions` is a list of strings"),
            ("document_types = [{ name = \"Markdown\", types = [\"markdown\"] }]", "not a uniform type identifier"),
            ("document_types = [{ name = \"Markdown\", extensions = [\"md\"], role = \"Reader\" }]", "`role` is one of Editor, Viewer, Shell, None"),
            ("document_types = [{ name = \"Markdown\", extensions = [\"md\"], rank = \"First\" }]", "`rank` is one of Owner"),
            ("document_types = [{ name = \"Markdown\", extensions = [\"md\"], icon = \"md.icns\" }]", "unknown setting `icon`"),
            ("url_schemes = [\"notes\"]\ninfo = { CFBundleURLTypes = [] }", "`info` cannot set `CFBundleURLTypes`, which `url_schemes` sets"),
        ] {
            let e = read_with(bad).unwrap_err();
            assert!(e.contains("[app.macos]") && e.contains(says), "{}: {}", bad, e);
        }
        // Without `url_schemes`, `info` may still give the URL types itself.
        assert!(read_with("info = { CFBundleURLTypes = [] }").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signing_arguments() {
        let mut a = app();
        let ad_hoc = Signing::of(&a, None);
        assert!(ad_hoc.ad_hoc() && !ad_hoc.hardened);
        assert_eq!(ad_hoc.codesign_args(Path::new("A.app")), ["--force", "--sign", "-", "A.app"]);
        let named = Signing::of(&a, Some("Developer ID Application: A (T)"));
        assert_eq!(named.codesign_args(Path::new("A.app")), ["--force", "--sign", "Developer ID Application: A (T)", "--options", "runtime", "--timestamp", "A.app"]);
        a.mac.sign = Some("Apple Development: A".into());
        a.mac.hardened_runtime = Some(false);
        a.mac.entitlements = Some("e.plist".into());
        let from_table = Signing::of(&a, None);
        assert_eq!(from_table.codesign_args(Path::new("A.app")), ["--force", "--sign", "Apple Development: A", "--timestamp", "--entitlements", "e.plist", "A.app"]);
        assert_eq!(dmg_path(Path::new("dist/A.app")), Path::new("dist/A.dmg"));
    }

    #[test]
    fn notary_credentials_and_answers() {
        let mut a = app();
        let none = |_: &str| None;
        assert!(NotaryAuth::find(&a, none).unwrap_err().contains("store-credentials"));
        let env = |k: &str| match k {
            "UNI_NOTARY_KEY" => Some("k.p8".to_string()),
            "UNI_NOTARY_KEY_ID" => Some("ID".to_string()),
            "UNI_NOTARY_ISSUER" => Some("ISS".to_string()),
            _ => None,
        };
        let key = NotaryAuth::find(&a, env).unwrap();
        assert_eq!(notary_args(Path::new("A.dmg"), &key), ["notarytool", "submit", "A.dmg", "--key", "k.p8", "--key-id", "ID", "--issuer", "ISS", "--wait", "--output-format", "json"]);
        assert!(NotaryAuth::find(&a, |k: &str| if k == "UNI_NOTARY_KEY" { Some("k".into()) } else { None }).unwrap_err().contains("needs all of"));
        a.mac.notary_profile = Some("uni".into());
        let profile = NotaryAuth::find(&a, env).unwrap();
        assert_eq!(profile, NotaryAuth::Profile("uni".into()));
        assert!(notary_result("{\"id\": \"abc\", \"status\": \"Accepted\", \"message\": \"ok\"}", &profile).is_ok());
        let e = notary_result("{\"id\": \"abc\", \"status\": \"Invalid\"}", &profile).unwrap_err();
        assert!(e.contains("Invalid") && e.contains("xcrun notarytool log abc --keychain-profile uni"), "{}", e);
    }

    #[test]
    fn an_app_for_the_simulator_may_use_its_keychain() {
        let e = ios_simulated_entitlements("dev.a&b");
        assert!(e.contains("<key>application-identifier</key>\n\t<string>dev.a&amp;b</string>"), "{}", e);
        assert!(e.contains("<key>keychain-access-groups</key>\n\t<array>\n\t\t<string>dev.a&amp;b</string>"), "{}", e);
    }
}
