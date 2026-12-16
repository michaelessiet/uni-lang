//! Seeing a program's files change, for `uni run --watch` and `uni dev`: the kernel's file
//! events where there are some (inotify on Linux, kqueue on macOS and the BSDs), and a look at
//! every file's time every few milliseconds elsewhere. Either way a change is only a hint:
//! the caller reads the files and compares what they hold with what it built from.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Watches a set of files and folders.
pub struct Watcher {
    imp: Imp,
    files: Vec<PathBuf>,
    /// For the fallback: each file's time and size when last looked at.
    stamps: HashMap<PathBuf, Option<(SystemTime, u64)>>,
}

enum Imp {
    #[cfg(target_os = "linux")]
    Inotify(inotify::Inotify),
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    Kqueue(kqueue::Kqueue),
    Poll,
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Watcher {
    pub fn new() -> Watcher {
        let off = std::env::var("UNI_DEV_WATCH").is_ok_and(|v| v == "poll");
        #[cfg(target_os = "linux")]
        let imp = match inotify::Inotify::new() {
            Some(i) if !off => Imp::Inotify(i),
            _ => Imp::Poll,
        };
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
        let imp = match kqueue::Kqueue::new() {
            Some(k) if !off => Imp::Kqueue(k),
            _ => Imp::Poll,
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
        let imp = {
            let _ = off;
            Imp::Poll
        };
        Watcher { imp, files: vec![], stamps: HashMap::new() }
    }

    /// What is watched: `files` (a folder among them stands for what is in it).
    pub fn watch(&mut self, files: &[PathBuf]) {
        self.files = files.to_vec();
        self.stamps = files.iter().map(|f| (f.clone(), stamp(f))).collect();
        let ok = match &mut self.imp {
            #[cfg(target_os = "linux")]
            Imp::Inotify(i) => i.watch(files),
            #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
            Imp::Kqueue(k) => k.watch(files),
            Imp::Poll => true,
        };
        if !ok {
            self.imp = Imp::Poll;
        }
    }

    /// The watched files and folders whose time is after `since`: those written before they
    /// were watched, which the kernel does not tell of (kqueue, and the times `watch` took).
    pub fn changed_since(&self, since: SystemTime) -> Vec<PathBuf> {
        self.files.iter().filter(|f| std::fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|t| t > since)).cloned().collect()
    }

    /// Whether the kernel tells of changes, rather than the files being looked at in turn.
    pub fn evented(&self) -> bool {
        !matches!(self.imp, Imp::Poll)
    }

    /// Whether the kernel says when a file being written is closed, so that a burst of
    /// events need only be waited out briefly once it is.
    pub fn sees_closes(&self) -> bool {
        #[cfg(target_os = "linux")]
        if matches!(self.imp, Imp::Inotify(_)) {
            return true;
        }
        false
    }

    /// Waits at most `limit` for a watched file to change: the files that may have changed,
    /// none if nothing did in that time.
    pub fn wait(&mut self, limit: Duration) -> Vec<PathBuf> {
        match &mut self.imp {
            #[cfg(target_os = "linux")]
            Imp::Inotify(i) => i.wait(limit, &self.files),
            #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
            Imp::Kqueue(k) => k.wait(limit, &self.files),
            Imp::Poll => {
                // A look at a few files' times every 5 ms costs next to nothing.
                let end = Instant::now() + limit;
                loop {
                    let changed: Vec<PathBuf> = self.files.iter().filter(|f| stamp(f) != *self.stamps.get(*f).unwrap_or(&None)).cloned().collect();
                    if !changed.is_empty() {
                        for f in &changed {
                            self.stamps.insert(f.clone(), stamp(f));
                        }
                        return changed;
                    }
                    let now = Instant::now();
                    if now >= end {
                        return vec![];
                    }
                    std::thread::sleep((end - now).min(Duration::from_millis(5)));
                }
            }
        }
    }

    /// Waits for a burst of events to end: until nothing more happened for `quiet`, a file
    /// being written was closed, or `most` passed. The files that changed meanwhile.
    pub fn settle(&mut self, quiet: Duration, most: Duration) -> Vec<PathBuf> {
        let end = Instant::now() + most;
        let mut out: Vec<PathBuf> = vec![];
        loop {
            let now = Instant::now();
            if now >= end {
                return out;
            }
            // A file still open for writing is waited for, not read half-written.
            let writing = match &self.imp {
                #[cfg(target_os = "linux")]
                Imp::Inotify(i) => i.writing(),
                _ => false,
            };
            let step = if writing { (end - now).min(Duration::from_millis(20)) } else { quiet.min(end - now) };
            let more = self.wait(step);
            if more.is_empty() && !writing {
                return out;
            }
            for p in more {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod inotify {
    use std::collections::{HashMap, HashSet};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    extern "C" {
        fn inotify_init1(flags: i32) -> i32;
        fn inotify_add_watch(fd: i32, path: *const std::os::raw::c_char, mask: u32) -> i32;
        fn inotify_rm_watch(fd: i32, wd: i32) -> i32;
        fn read(fd: i32, buf: *mut u8, n: usize) -> isize;
        fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
        fn close(fd: i32) -> i32;
    }

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    const IN_NONBLOCK: i32 = 0o4000;
    const IN_CLOEXEC: i32 = 0o2000000;
    const IN_MODIFY: u32 = 0x2;
    const IN_ATTRIB: u32 = 0x4;
    const IN_CLOSE_WRITE: u32 = 0x8;
    const IN_OPEN: u32 = 0x20;
    const IN_MOVED_FROM: u32 = 0x40;
    const IN_MOVED_TO: u32 = 0x80;
    const IN_CREATE: u32 = 0x100;
    const IN_DELETE: u32 = 0x200;
    const IN_DELETE_SELF: u32 = 0x400;
    const IN_MOVE_SELF: u32 = 0x800;
    const IN_IGNORED: u32 = 0x8000;

    pub struct Inotify {
        fd: i32,
        /// Watched folders, by watch descriptor: the files in each that are watched, by name,
        /// and the folder as it was named when it is watched itself (an `assets` folder).
        dirs: HashMap<i32, (Vec<(std::ffi::OsString, PathBuf)>, Option<PathBuf>)>,
        /// Files of the program being written now (changed, not yet closed).
        open: HashSet<PathBuf>,
    }

    impl Inotify {
        pub fn new() -> Option<Inotify> {
            let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
            if fd < 0 {
                return None;
            }
            Some(Inotify { fd, dirs: HashMap::new(), open: HashSet::new() })
        }

        /// Watches the folder of each file, so that a file an editor replaces (written beside
        /// it, then renamed over it) is seen as well as one written in place.
        pub fn watch(&mut self, files: &[PathBuf]) -> bool {
            for wd in self.dirs.keys().copied().collect::<Vec<_>>() {
                unsafe { inotify_rm_watch(self.fd, wd) };
            }
            self.dirs.clear();
            self.open.clear();
            // Each folder by the name given to the kernel, with what is watched in it.
            let mut dirs: Vec<(PathBuf, Vec<(std::ffi::OsString, PathBuf)>, Option<PathBuf>)> = vec![];
            for f in files {
                let (d, entry, whole) = if f.is_dir() {
                    (f.clone(), None, Some(f.clone()))
                } else {
                    let Some(name) = f.file_name() else { continue };
                    (parent(f), Some((name.to_os_string(), f.clone())), None)
                };
                let i = match dirs.iter().position(|x| x.0 == d) {
                    Some(i) => i,
                    None => {
                        dirs.push((d, vec![], None));
                        dirs.len() - 1
                    }
                };
                dirs[i].1.extend(entry);
                if whole.is_some() {
                    dirs[i].2 = whole;
                }
            }
            let mask = IN_MODIFY | IN_ATTRIB | IN_CLOSE_WRITE | IN_OPEN | IN_MOVED_FROM | IN_MOVED_TO | IN_CREATE | IN_DELETE | IN_DELETE_SELF | IN_MOVE_SELF;
            for (d, entries, whole) in dirs {
                let Ok(c) = CString::new(d.as_os_str().as_bytes()) else { return false };
                let wd = unsafe { inotify_add_watch(self.fd, c.as_ptr(), mask) };
                if wd < 0 {
                    return false;
                }
                let e = self.dirs.entry(wd).or_insert((vec![], None));
                e.0.extend(entries);
                if whole.is_some() {
                    e.1 = whole;
                }
            }
            true
        }

        pub fn writing(&self) -> bool {
            !self.open.is_empty()
        }

        pub fn wait(&mut self, limit: Duration, _files: &[PathBuf]) -> Vec<PathBuf> {
            let end = Instant::now() + limit;
            let mut out: Vec<PathBuf> = vec![];
            loop {
                let left = end.saturating_duration_since(Instant::now());
                let mut p = PollFd { fd: self.fd, events: 1, revents: 0 };
                let ms = if out.is_empty() { left.as_millis().min(i32::MAX as u128) as i32 } else { 0 };
                let n = unsafe { poll(&mut p, 1, ms) };
                if n <= 0 {
                    return out;
                }
                let mut buf = [0u8; 16384];
                let got = unsafe { read(self.fd, buf.as_mut_ptr(), buf.len()) };
                if got <= 0 {
                    return out;
                }
                let mut at = 0usize;
                while at + 16 <= got as usize {
                    let wd = i32::from_ne_bytes(buf[at..at + 4].try_into().unwrap());
                    let mask = u32::from_ne_bytes(buf[at + 4..at + 8].try_into().unwrap());
                    let len = u32::from_ne_bytes(buf[at + 12..at + 16].try_into().unwrap()) as usize;
                    let name = &buf[at + 16..(at + 16 + len).min(got as usize)];
                    let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
                    at += 16 + len;
                    let Some((entries, whole)) = self.dirs.get(&wd) else { continue };
                    if mask & IN_IGNORED != 0 {
                        continue;
                    }
                    let named = entries.iter().find(|(n, _)| n.as_bytes() == name).map(|(_, p)| p.clone());
                    let Some(hit) = named.clone().or_else(|| whole.clone()) else { continue };
                    let path = named.unwrap_or_else(|| hit.join(std::ffi::OsStr::from_bytes(name)));
                    if mask & IN_OPEN != 0 {
                        // Opened, perhaps to be read: it is being written only once it changes.
                        continue;
                    }
                    if mask & IN_MODIFY != 0 {
                        self.open.insert(path.clone());
                    }
                    if mask & (IN_CLOSE_WRITE | IN_DELETE | IN_MOVED_FROM | IN_MOVED_TO | IN_CREATE) != 0 {
                        self.open.remove(&path);
                    }
                    if !out.contains(&hit) {
                        out.push(hit);
                    }
                }
            }
        }
    }

    impl Drop for Inotify {
        fn drop(&mut self) {
            unsafe { close(self.fd) };
        }
    }

    fn parent(f: &Path) -> PathBuf {
        match f.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
mod kqueue {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// `struct kevent` of macOS and the BSDs on 64-bit machines.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KEvent {
        ident: usize,
        filter: i16,
        flags: u16,
        fflags: u32,
        data: isize,
        udata: *mut std::ffi::c_void,
        #[cfg(target_os = "freebsd")]
        ext: [u64; 4],
    }

    #[repr(C)]
    struct TimeSpec {
        sec: i64,
        nsec: i64,
    }

    extern "C" {
        fn kqueue() -> i32;
        fn kevent(kq: i32, changes: *const KEvent, nchanges: i32, events: *mut KEvent, nevents: i32, timeout: *const TimeSpec) -> i32;
        fn open(path: *const std::os::raw::c_char, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
    }

    const EVFILT_VNODE: i16 = -4;
    const EV_ADD: u16 = 0x1;
    const EV_ENABLE: u16 = 0x4;
    const EV_CLEAR: u16 = 0x20;
    const NOTE_DELETE: u32 = 0x1;
    const NOTE_WRITE: u32 = 0x2;
    const NOTE_EXTEND: u32 = 0x4;
    const NOTE_ATTRIB: u32 = 0x8;
    const NOTE_RENAME: u32 = 0x20;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const O_EVTONLY: i32 = 0x8000;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    const O_EVTONLY: i32 = 0; // O_RDONLY
    const O_CLOEXEC_FLAG: i32 = if cfg!(any(target_os = "macos", target_os = "ios")) { 0x0100_0000 } else { 0x0010_0000 };

    pub struct Kqueue {
        kq: i32,
        /// Each watched file or folder, with its descriptor.
        fds: Vec<(i32, PathBuf)>,
    }

    impl Kqueue {
        pub fn new() -> Option<Kqueue> {
            let kq = unsafe { kqueue() };
            if kq < 0 {
                return None;
            }
            Some(Kqueue { kq, fds: vec![] })
        }

        fn close_all(&mut self) {
            for (fd, _) in self.fds.drain(..) {
                unsafe { close(fd) };
            }
        }

        /// Each file, and each file's folder: a file replaced by a rename is a write to its
        /// folder, after which the file is opened again.
        pub fn watch(&mut self, files: &[PathBuf]) -> bool {
            self.close_all();
            let mut paths: Vec<PathBuf> = vec![];
            for f in files {
                let d = match f.parent() {
                    Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
                    _ => PathBuf::from("."),
                };
                for p in [f.clone(), d] {
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            }
            for p in paths {
                self.add(&p);
            }
            true
        }

        fn add(&mut self, p: &Path) {
            let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return };
            let fd = unsafe { open(c.as_ptr(), O_EVTONLY | O_CLOEXEC_FLAG) };
            if fd < 0 {
                return;
            }
            let ev = KEvent {
                ident: fd as usize,
                filter: EVFILT_VNODE,
                flags: EV_ADD | EV_ENABLE | EV_CLEAR,
                fflags: NOTE_DELETE | NOTE_WRITE | NOTE_EXTEND | NOTE_ATTRIB | NOTE_RENAME,
                data: 0,
                udata: std::ptr::null_mut(),
                #[cfg(target_os = "freebsd")]
                ext: [0; 4],
            };
            if unsafe { kevent(self.kq, &ev, 1, std::ptr::null_mut(), 0, std::ptr::null()) } < 0 {
                unsafe { close(fd) };
                return;
            }
            self.fds.push((fd, p.to_path_buf()));
        }

        pub fn wait(&mut self, limit: Duration, files: &[PathBuf]) -> Vec<PathBuf> {
            let ts = TimeSpec { sec: limit.as_secs() as i64, nsec: limit.subsec_nanos() as i64 };
            let mut evs = [KEvent {
                ident: 0,
                filter: 0,
                flags: 0,
                fflags: 0,
                data: 0,
                udata: std::ptr::null_mut(),
                #[cfg(target_os = "freebsd")]
                ext: [0; 4],
            }; 32];
            let n = unsafe { kevent(self.kq, std::ptr::null(), 0, evs.as_mut_ptr(), evs.len() as i32, &ts) };
            if n <= 0 {
                return vec![];
            }
            let mut out: Vec<PathBuf> = vec![];
            let mut renamed = false;
            for e in &evs[..n as usize] {
                let Some((_, p)) = self.fds.iter().find(|(fd, _)| *fd as usize == e.ident) else { continue };
                if e.fflags & (NOTE_DELETE | NOTE_RENAME) != 0 || p.is_dir() {
                    renamed = true;
                }
                if p.is_dir() {
                    // Something in a folder changed: any of the files in it may have.
                    out.extend(files.iter().filter(|f| f.parent() == Some(p.as_path()) || **f == *p).cloned());
                } else {
                    out.push(p.clone());
                }
            }
            if renamed {
                // A file replaced by another: watch the new one.
                let files = files.to_vec();
                self.watch(&files);
            }
            out.sort();
            out.dedup();
            out
        }
    }

    impl Drop for Kqueue {
        fn drop(&mut self) {
            self.close_all();
            unsafe { close(self.kq) };
        }
    }
}
