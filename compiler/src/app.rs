//! `uni build --app`: a macOS application bundle around the executable, described by the
//! `[app]` table of the project's `uni.toml`:
//!
//! ```toml
//! [app]
//! name = "Activity"                   # the bundle's and the executable's name
//! id = "dev.example.activity"         # CFBundleIdentifier, Android's application ID
//! version = "1.2.0"                   # by default the [package] version
//! icon = "icon.png"                   # a square PNG, 16 to 1024 pixels: AppIcon.icns
//! args = ["--window"]                 # the arguments when the app is opened without any
//! ```
//!
//! The bundle holds `Contents/Info.plist`, `Contents/PkgInfo`, the executable in
//! `Contents/MacOS` under the app's name, and the icon in `Contents/Resources`. The executable is
//! the program itself, not a launcher script: `args` are built into it (`UNI_APP_ARGS` in the
//! runtime's `uni_init`), and are what it is given when the Finder or the Dock opens it with
//! none.

use crate::toml::Value;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct App {
    pub name: String,
    pub id: String,
    pub version: String,
    pub icon: Option<PathBuf>,
    pub args: Vec<String>,
}

/// The app the `uni.toml` in `root` describes; every setting has a default, from `[package]`
/// or from `stem`, the name of the file or folder being built.
pub fn read(root: &Path, stem: &str) -> Result<App, String> {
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
    Ok(App { name, id, version, icon, args })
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
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n");
    for (k, v) in entries {
        s.push_str(&format!("\t<key>{}</key>\n\t{}\n", k, v));
    }
    s.push_str("</dict>\n</plist>\n");
    s
}

/// An `.icns` file holding a PNG image as it is: macOS scales it to the sizes it shows. The
/// image is square, of a size the format has a type for.
pub fn icns(png: &[u8]) -> Result<Vec<u8>, String> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return Err("the icon is not a PNG file".into());
    }
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    let kind: &[u8; 4] = match (width, height) {
        (16, 16) => b"icp4",
        (32, 32) => b"icp5",
        (64, 64) => b"icp6",
        (128, 128) => b"ic07",
        (256, 256) => b"ic08",
        (512, 512) => b"ic09",
        (1024, 1024) => b"ic10",
        _ => return Err(format!("the icon is {} by {} pixels; it must be square, of 16, 32, 64, 128, 256, 512 or 1024 (1024 looks best)", width, height)),
    };
    let entry = 8 + png.len();
    let mut out = Vec::with_capacity(8 + entry);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&((8 + entry) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(&(entry as u32).to_be_bytes());
    out.extend_from_slice(png);
    Ok(out)
}

/// Where the executable goes in the bundle at `out`.
pub fn executable(app: &App, out: &Path) -> PathBuf {
    out.join("Contents").join("MacOS").join(&app.name)
}

/// Clears the way for the executable at `executable(app, out)`: anything else in
/// `Contents/MacOS` goes, except its debug information after `-g`. That is an executable of an
/// earlier name, which nothing would start, or one whose name differs from the app's only in
/// case: on macOS the same file, which would keep the old name if it were written over.
pub fn prepare(app: &App, out: &Path) {
    if let Ok(entries) = std::fs::read_dir(out.join("Contents").join("MacOS")) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name != app.name && name != format!("{}.dSYM", app.name) {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
}

/// Writes the bundle's files around its executable, which is already at `executable(app, out)`.
pub fn finish(app: &App, out: &Path) -> Result<(), String> {
    let contents = out.join("Contents");
    let write = |p: PathBuf, data: &[u8]| std::fs::write(&p, data).map_err(|e| format!("cannot write {}: {}", p.display(), e));
    let resources = contents.join("Resources");
    let icon_file = resources.join("AppIcon.icns");
    let _ = std::fs::remove_file(&icon_file);
    if let Some(icon) = &app.icon {
        let png = std::fs::read(icon).map_err(|e| format!("cannot read the icon {}: {}", icon.display(), e))?;
        let data = icns(&png).map_err(|e| format!("{}: {}", icon.display(), e))?;
        std::fs::create_dir_all(&resources).map_err(|e| format!("cannot write {}: {}", resources.display(), e))?;
        write(icon_file, &data)?;
    }
    write(contents.join("Info.plist"), info_plist(app, app.icon.is_some()).as_bytes())?;
    write(contents.join("PkgInfo"), b"APPL????")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App { name: "Activity & Co".into(), id: "dev.example.activity".into(), version: "1.2.0".into(), icon: None, args: vec![] }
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
    fn c_strings_are_escaped() {
        assert_eq!(c_strings(&["--window".into(), "a \"b\" \\c".into(), "é".into()]), "\"--window\",\"a \\\"b\\\" \\\\c\",\"\\303\\251\"");
    }

    #[test]
    fn icns_wraps_a_png() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&512u32.to_be_bytes());
        png.extend_from_slice(&512u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        let i = icns(&png).unwrap();
        assert_eq!(&i[..4], b"icns");
        assert_eq!(u32::from_be_bytes([i[4], i[5], i[6], i[7]]) as usize, i.len());
        assert_eq!(&i[8..12], b"ic09");
        assert_eq!(&i[16..], &png[..]);
        png[19] = 0;
        png[18] = 1;
        assert!(icns(&png).unwrap_err().contains("must be square"));
    }

    #[test]
    fn read_has_defaults_and_checks() {
        let dir = std::env::temp_dir().join(format!("uni-app-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read_with = |toml: &str| {
            std::fs::write(dir.join("uni.toml"), toml).unwrap();
            read(&dir, "stem")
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
}
