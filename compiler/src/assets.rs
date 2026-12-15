//! Assets: the files of a project's `assets` folder, which a program reads by their path in it
//! (SPEC.md section 12.3; docs/decisions/0025-assets.md).
//!
//! ```uni
//! Image(ui.asset("images/logo.png"), "Logo")
//! const words = assets.text("words.txt")?
//! ```
//!
//! A path given to `ui.asset`, `assets.read` or `assets.text` is checked when compiling: it is
//! written out as a string, and names a file of the folder. `uni run`, `uni test` and `uni dev`
//! read the files from the folder, so a changed file shows at once; `uni build` puts every file
//! of the folder into the executable, which then needs nothing beside it, except in an Android
//! app, whose files are the APK's `assets/`, read with `AAssetManager`. Either way the
//! program sees the same: the C this module writes (`c_source`) answers for the files, and
//! `std assets` asks it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The folder, at the root of the project (where `uni.toml` is, else the entry file's folder).
pub const FOLDER: &str = "assets";

/// What a function takes from the folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wants {
    /// Any file.
    File,
    /// An image `ui` can show.
    Picture,
}

/// The standard library functions whose first argument is an asset's path.
const FUNCTIONS: &[(&str, &str, Wants)] = &[("assets", "read", Wants::File), ("assets", "text", Wants::File), ("ui", "asset", Wants::Picture)];

/// The extensions of the images `ui.asset` shows.
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg"];

/// Whether the function `module.name` takes an asset's path, and which files.
pub fn wants(module: &str, name: &str) -> Option<Wants> {
    FUNCTIONS.iter().find(|(m, n, _)| *m == module && *n == name).map(|(_, _, w)| *w)
}

static EMBED: AtomicBool = AtomicBool::new(false);

/// `uni build` puts the files into the executable; the other commands read the folder.
pub fn set_embed(embed: bool) {
    EMBED.store(embed, Ordering::Relaxed);
}

static IN_APK: AtomicBool = AtomicBool::new(false);

/// An Android app's assets are files in its APK, which the program reads there
/// (`AAssetManager`): the library holds neither them nor a path of this machine.
pub fn set_in_apk(in_apk: bool) {
    IN_APK.store(in_apk, Ordering::Relaxed);
}

/// The folder of a project, by its root.
pub fn folder(root: &Path) -> PathBuf {
    root.join(FOLDER)
}

/// Every file of the folder, as paths in it with `/` between their parts, in order. Files and
/// folders whose names start with `.` are left out, as `.DS_Store` should be.
pub fn list(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<(String, PathBuf)> = rd.filter_map(|e| e.ok()).map(|e| (e.file_name().to_string_lossy().to_string(), e.path())).collect();
        entries.sort();
        for (name, path) in entries {
            if name.starts_with('.') {
                continue;
            }
            let rel = if prefix.is_empty() { name.clone() } else { format!("{}/{}", prefix, name) };
            if path.is_dir() {
                walk(&path, &rel, out);
            } else if path.is_file() {
                out.push(rel);
            }
        }
    }
    let mut out = vec![];
    walk(&folder(root), "", &mut out);
    out
}

/// Why a path cannot name an asset: the message, the label under the path, and the path meant
/// when one is close.
pub struct Problem {
    pub message: String,
    pub label: String,
    pub meant: Option<String>,
}

/// Checks the path an asset function was given, against the folder of the project at `root`.
pub fn check(root: &Path, name: &str, wants: Wants) -> Result<(), Problem> {
    let shown = format!("{}/{}", FOLDER, name);
    let problem = |message: String, label: String| Err(Problem { message, label, meant: None });
    if name.is_empty() {
        return problem("an asset's path is empty".into(), format!("write the path of a file in the `{}` folder, as in \"images/logo.png\"", FOLDER));
    }
    if name.starts_with('/') || name.contains('\\') || name.split('/').any(|p| p == ".." || p == "." || p.is_empty()) {
        return problem(
            format!("`{}` is not a path in the `{}` folder", name, FOLDER),
            format!("an asset's path starts in the `{}` folder, with `/` between its parts and no `..`, as in \"images/logo.png\"", FOLDER),
        );
    }
    let path = folder(root).join(name);
    if path.is_dir() && listed(root, name) {
        return problem(format!("`{}` is a folder", shown), "name a file inside it".into());
    }
    // The name as the folder holds it, byte for byte: the file system may find
    // `Images/Logo.png` for `images/logo.png`, or a name in another Unicode normal form, but
    // the executable and the APK look names up exactly.
    if !path.is_file() || !listed(root, name) {
        let files = list(root);
        let wanted: Vec<&String> = files.iter().filter(|f| wants == Wants::File || is_picture(f)).collect();
        let meant = wanted.iter().map(|f| (crate::diag::edit_distance(&f.to_lowercase(), &name.to_lowercase()), *f)).filter(|(d, f)| *d <= (f.len() / 3).max(2)).min_by_key(|(d, _)| *d).map(|(_, f)| f.to_string());
        let label = if !folder(root).is_dir() {
            format!("there is no `{}` folder in {}; make one and put the file in it", FOLDER, root.display())
        } else if let Some(m) = &meant {
            format!("there is `{}/{}`", FOLDER, m)
        } else {
            format!("there is no such file in the `{}` folder", FOLDER)
        };
        return Err(Problem { message: format!("no asset `{}`", shown), label, meant });
    }
    if wants == Wants::Picture && !is_picture(name) {
        return problem(format!("`{}` is not an image `ui` can show", shown), "`ui.asset` takes PNG and JPEG images; `assets.read` gives any file's bytes".to_string());
    }
    Ok(())
}

/// Whether each part of a path in the folder is the name of an entry of the folder before it,
/// exactly, and none is left out of the folder as `list` leaves them out (a name that starts
/// with `.`).
fn listed(root: &Path, name: &str) -> bool {
    let mut dir = folder(root);
    for part in name.split('/') {
        if part.starts_with('.') {
            return false;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { return false };
        if !rd.filter_map(|e| e.ok()).any(|e| e.file_name().to_str() == Some(part)) {
            return false;
        }
        dir = dir.join(part);
    }
    true
}

pub fn is_picture(name: &str) -> bool {
    name.rsplit_once('.').map_or(false, |(_, ext)| PICTURES.contains(&ext.to_ascii_lowercase().as_str()))
}

/// The width and height of a PNG file, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    Some((be(&bytes[16..20]), be(&bytes[20..24])))
}

/// The width and height of a JPEG file, from its frame header: the segments before it are
/// read past, so `bytes` should hold the file's start up to there (EXIF data may take 64 KB).
/// The size is as stored, before any EXIF orientation turns it.
pub fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    loop {
        while *bytes.get(i)? != 0xFF {
            i += 1;
        }
        while *bytes.get(i)? == 0xFF {
            i += 1;
        }
        let m = bytes[i];
        i += 1;
        if m == 0xD8 || m == 0xD9 || m == 0xDA {
            return None;
        }
        if m == 0x01 || (0xD0..=0xD7).contains(&m) {
            continue;
        }
        let len = u16::from_be_bytes([*bytes.get(i)?, *bytes.get(i + 1)?]) as usize;
        if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
            let h = u16::from_be_bytes([*bytes.get(i + 3)?, *bytes.get(i + 4)?]);
            let w = u16::from_be_bytes([*bytes.get(i + 5)?, *bytes.get(i + 6)?]);
            return Some((w as u32, h as u32));
        }
        i += len.max(2);
    }
}

/// A size in bytes, as people read it.
pub fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{} bytes", n)
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

/// The C that answers `std assets` for the project at `root`: with `uni build`, a table of
/// every file of the folder and its bytes; otherwise the folder's path, to read them from. A
/// file of the folder that cannot be read is an error, rather than an asset missing from the
/// executable.
pub fn c_source(root: &Path) -> Result<String, String> {
    let in_apk = IN_APK.load(Ordering::Relaxed);
    let embed = EMBED.load(Ordering::Relaxed) && !in_apk;
    let mut c = String::from("// The assets of a Uni program (compiler/src/assets.rs).\n#include <stdint.h>\n#include <string.h>\n\n");
    let mut entries = vec![];
    if embed {
        for (i, name) in list(root).iter().enumerate() {
            let path = folder(root).join(name);
            let bytes = std::fs::read(&path).map_err(|e| format!("the asset {} cannot be read: {}", path.display(), e))?;
            c.push_str(&format!("static const unsigned char uni_asset_{}[] =\n", i));
            literal(&bytes, &mut c);
            c.push_str(";\n");
            entries.push(format!("    {{ {}, {}, uni_asset_{}, {} }},\n", c_string(name), name.len(), i, bytes.len()));
        }
    }
    c.push_str("typedef struct { const char *name; int64_t name_len; const unsigned char *data; int64_t len; } uni_asset_entry;\n");
    c.push_str(&format!("static const uni_asset_entry uni_asset_table[] = {{\n{}    {{ 0, 0, 0, 0 }}\n}};\n", entries.concat()));
    // Read from the folder: its path. Built in: none, and no path of the machine it was built on.
    let dir = if embed || in_apk { String::new() } else { folder(root).canonicalize().unwrap_or(folder(root)).display().to_string() };
    c.push_str(&format!("static const char uni_asset_folder_path[] = {};\n\n", c_string(&dir)));
    c.push_str(
        r#"#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>

static const uni_asset_entry *uni_asset_find(const uint8_t *name, int64_t len) {
    for (const uni_asset_entry *e = uni_asset_table; e->name; e++) {
        if (e->name_len == len && memcmp(e->name, name, (size_t)len) == 0) return e;
    }
    return 0;
}

/* Whether a name is one `uni build` could put in the executable: parts between single `/`s,
   none empty or starting with `.` (so no `..`), no `\` or NUL. Read from the folder, any other
   name could reach outside it. */
static int uni_asset_name_ok(const uint8_t *name, int64_t len) {
    if (len <= 0) return 0;
    int64_t start = 0;
    for (int64_t i = 0; i <= len; i++) {
        if (i == len || name[i] == '/') {
            if (i == start || name[start] == '.') return 0;
            start = i + 1;
        } else if (name[i] == '\\' || name[i] == 0) {
            return 0;
        }
    }
    return 1;
}

/* Whether each part of `path` after its first `dir` bytes is spelled as its folder holds it:
   byte for byte, as a built program looks names up. On a file system that ignores case or
   Unicode form (macOS's), `Words.txt` would otherwise open `words.txt`. */
static int uni_asset_spelled(char *path, size_t dir) {
    size_t at = dir + 1;
    for (;;) {
        char *slash = strchr(path + at, '/');
        if (slash) *slash = 0;
        path[at - 1] = 0;
        DIR *d = opendir(path);
        path[at - 1] = '/';
        int found = 0;
        if (d) {
            struct dirent *e;
            while (!found && (e = readdir(d))) found = strcmp(e->d_name, path + at) == 0;
            closedir(d);
        }
        if (!slash) return found;
        *slash = '/';
        if (!found) return 0;
        at = (size_t)(slash - path) + 1;
    }
}

/* The file of an asset in the folder, opened for reading, with its size; null when there is no
   such file, or the name is a folder's or names no asset. */
static FILE *uni_asset_open(const uint8_t *name, int64_t len, int64_t *size) {
    size_t dir = strlen(uni_asset_folder_path);
    if (dir == 0 || !uni_asset_name_ok(name, len)) return 0;
    char *path = (char *)malloc(dir + 1 + (size_t)len + 1);
    if (!path) return 0;
    memcpy(path, uni_asset_folder_path, dir);
    path[dir] = '/';
    memcpy(path + dir + 1, name, (size_t)len);
    path[dir + 1 + len] = 0;
    FILE *f = uni_asset_spelled(path, dir) ? fopen(path, "rb") : 0;
    free(path);
    if (!f) return 0;
    struct stat st;
    if (fstat(fileno(f), &st) != 0 || !S_ISREG(st.st_mode)) {
        fclose(f);
        return 0;
    }
    *size = (int64_t)st.st_size;
    return f;
}

#ifdef UNI_ANDROID_APP
/* In an Android app the assets are the APK's (`src/android_app.c`). */
#include <android/asset_manager.h>
extern AAssetManager *uni_android_assets;

static AAsset *uni_asset_android(const uint8_t *name, int64_t len) {
    if (!uni_android_assets) return 0;
    char *path = (char *)malloc((size_t)len + 1);
    if (!path) return 0;
    memcpy(path, name, (size_t)len);
    path[len] = 0;
    AAsset *a = AAssetManager_open(uni_android_assets, path, AASSET_MODE_STREAMING);
    free(path);
    return a;
}
#endif

/* The size of an asset, or -1 when there is none of this name. */
int64_t uni_asset_size(const uint8_t *name, int64_t len) {
#ifdef UNI_ANDROID_APP
    AAsset *a = uni_asset_android(name, len);
    if (!a) return -1;
    int64_t size = (int64_t)AAsset_getLength64(a);
    AAsset_close(a);
    return size;
#endif
    const uni_asset_entry *e = uni_asset_find(name, len);
    if (e) return e->len;
    int64_t n = -1;
    FILE *f = uni_asset_open(name, len, &n);
    if (!f) return -1;
    fclose(f);
    return n;
}

/* Copies at most `cap` bytes of an asset into `out`: how many, or -1 when it cannot be read. */
int64_t uni_asset_copy(const uint8_t *name, int64_t len, uint8_t *out, int64_t cap) {
#ifdef UNI_ANDROID_APP
    AAsset *a = uni_asset_android(name, len);
    if (!a) return -1;
    int64_t total = 0;
    while (total < cap) {
        int got = AAsset_read(a, out + total, (size_t)(cap - total < (1 << 30) ? cap - total : (1 << 30)));
        if (got < 0) {
            total = -1;
            break;
        }
        if (got == 0) break;
        total += got;
    }
    AAsset_close(a);
    return total;
#endif
    const uni_asset_entry *e = uni_asset_find(name, len);
    if (e) {
        int64_t n = e->len < cap ? e->len : cap;
        if (n > 0) memcpy(out, e->data, (size_t)n);
        return n;
    }
    int64_t size = 0;
    FILE *f = uni_asset_open(name, len, &size);
    if (!f) return -1;
    int64_t n = (int64_t)fread(out, 1, (size_t)cap, f);
    fclose(f);
    return n;
}
"#,
    );
    Ok(c)
}

/// `bytes` as C string literals of 64 bytes each.
fn literal(bytes: &[u8], c: &mut String) {
    if bytes.is_empty() {
        c.push_str("    \"\"");
        return;
    }
    for chunk in bytes.chunks(64) {
        c.push_str("    \"");
        for &b in chunk {
            match b {
                b'"' => c.push_str("\\\""),
                b'\\' => c.push_str("\\\\"),
                b'?' => c.push_str("\\?"),
                0x20..=0x7e => c.push(b as char),
                _ => c.push_str(&format!("\\{:03o}", b)),
            }
        }
        c.push_str("\"\n");
    }
    c.pop();
}

fn c_string(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'?' => out.push_str("\\?"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{:03o}", b)),
        }
    }
    out.push('"');
    out
}

/// For editors: the asset path being written at column `col` of `line`, when the string there
/// is the first argument of an asset function. Gives what the function takes, and the byte
/// range of the string's contents in the line (from after its opening quote to its closing
/// quote, or to the end of the line when it is not closed yet).
pub fn literal_at(line: &str, col: usize) -> Option<(Wants, usize, usize)> {
    let bytes = line.as_bytes();
    let col = col.min(bytes.len());
    // The strings of the line, by their quotes.
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if open.is_some() => i += 1,
            b'"' => match open {
                None => open = Some(i),
                Some(start) => {
                    if start < col && col <= i {
                        return wanted_before(&line[..start]).map(|w| (w, start + 1, i));
                    }
                    open = None;
                }
            },
            b'/' if open.is_none() && bytes.get(i + 1) == Some(&b'/') => break,
            _ => {}
        }
        i += 1;
    }
    let start = open?;
    if start < col {
        return wanted_before(&line[..start]).map(|w| (w, start + 1, line.len()));
    }
    None
}

/// The asset function whose call `before` ends with the opening of: `ui.asset(`, `assets.read(`.
fn wanted_before(before: &str) -> Option<Wants> {
    let t = before.trim_end();
    let t = t.strip_suffix('(')?.trim_end();
    let (module, name) = t.rsplit_once('.')?;
    let module: String = module.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().chars().rev().collect();
    wants(&module, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_given_to_asset_functions() {
        let line = r#"    Image(ui.asset("images/lo"), "Logo")"#;
        let at = line.find("lo\"").unwrap() + 2;
        let (w, lo, hi) = literal_at(line, at).unwrap();
        assert_eq!(w, Wants::Picture);
        assert_eq!(&line[lo..hi], "images/lo");
        // The label is not an asset.
        assert_eq!(literal_at(line, line.find("Logo").unwrap() + 2), None);
        let open = r#"const t = assets.text("wor"#;
        assert_eq!(literal_at(open, open.len()).map(|(w, lo, _)| (w, &open[lo..])), Some((Wants::File, "wor")));
        assert_eq!(literal_at(r#"print("images/a.png")"#, 9), None);
    }

    #[test]
    fn c_literals() {
        let mut c = String::new();
        literal(b"a\"\\?\x00\x7f9", &mut c);
        assert_eq!(c, "    \"a\\\"\\\\\\?\\000\\1779\"");
        assert_eq!(png_size(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x20"), Some((64, 32)));
        // A JFIF segment, then a frame of 37 rows of 45.
        assert_eq!(jpeg_size(b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x11\x08\0\x25\0\x2d\x03"), Some((45, 37)));
        assert_eq!(jpeg_size(b"\xff\xd8\xff\xe0\0\x10ab"), None);
        assert_eq!(size_text(2048), "2.0 KB");
    }
}
