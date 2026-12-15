//! The front end of `uni dev` (`dev.rs`), which keeps the checked program between changes.
//!
//! The first time, and whenever a change needs it, the program is loaded and checked whole,
//! as `uni run` would, with room left after each of its own files (`modules::DEV_ROOM`). The
//! checker, the program before and after monomorphization and what the checks of the whole
//! program found are kept. When a file then changes only inside one function's body, the
//! new text takes the old one's place, the file is parsed again, and only the bodies whose
//! code may have changed are checked again (`check/hot.rs`): the changed one and, when the
//! change outgrew the room left after that body (`modules::FN_ROOM`) and so moved the rest
//! of the file, the ones after it. Anything else (a declaration
//! changed, a generic function or `main` changed, an error) is done by checking the whole
//! program again, so the program a reload gives is always the one `uni run` would build.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::ast;
use crate::check::Checker;
use crate::diag::Diagnostic;
use crate::ir;
use crate::source::{Source, Span};
use crate::Loaded;

/// What a change needs, as `Front::fast` found.
pub enum Fast {
    /// The text is what was checked: nothing to do.
    Same,
    /// Only some functions changed: their ids in the monomorphized program, with the
    /// instances made for them.
    Changed(Vec<ir::FnId>),
    /// The whole program has to be checked again, for this reason.
    Full(String),
}

/// After this many changes checked body by body, the next one checks the whole program: the
/// trees and texts of old versions are kept until then.
const FAST_RUNS: usize = 100;
/// Or once the texts kept add up to this many bytes (each holds the standard library's too).
const KEPT_TEXT: usize = 96 << 20;

pub struct Front {
    // Declared first, so dropped first: it borrows from the boxes below.
    ckr: Option<Checker<'static>>,
    /// The checked program by the checker's function ids, for the move checks of changed
    /// bodies; and monomorphized, which code is generated from.
    pre: Option<ir::Program>,
    kept: Option<crate::mono::Kept>,
    needs: Option<crate::typeargs::Needs>,
    /// The checker's warnings, by the function whose body gave them.
    warnings: Vec<(usize, Diagnostic)>,
    /// The program's text, as loaded and then with each changed file put in its place.
    srcs: Vec<Box<Source>>,
    /// Files parsed again since the program was loaded. Older ones are kept: the checker may
    /// still point into them.
    asts: Vec<Box<ast::Program>>,
    /// Each module's current tree, and the file it is in.
    cur_ast: Vec<*const ast::Program>,
    module_file: Vec<Option<usize>>,
    /// Whether each file is the program's own: one it is written in, or the methods written
    /// for its component types (`components.rs`); not the standard library's.
    own_file: Vec<bool>,
    loaded: Option<Box<Loaded>>,
    fast_runs: usize,
    /// How long the last check took to read and parse the files, and to check them.
    pub load_time: std::time::Duration,
    pub check_time: std::time::Duration,
}

impl Default for Front {
    fn default() -> Self {
        Front { ckr: None, pre: None, kept: None, needs: None, warnings: vec![], srcs: vec![], asts: vec![], cur_ast: vec![], module_file: vec![], own_file: vec![], loaded: None, fast_runs: 0, load_time: Default::default(), check_time: Default::default() }
    }
}

/// Extends a borrow of something kept in a box of `Front` to the checker's lifetime. The box
/// is dropped only after the checker (`Front::reset`, and the order of `Front`'s fields).
unsafe fn forever<T>(x: &T) -> &'static T {
    unsafe { &*(x as *const T) }
}

impl Front {
    fn reset(&mut self) {
        self.ckr = None;
        *self = Front::default();
    }

    /// The program as loaded the last time it was loaded whole.
    pub fn loaded(&self) -> Option<&Loaded> {
        self.loaded.as_deref()
    }

    /// The program's text now.
    pub fn src(&self) -> &Source {
        self.srcs.last().map(|b| b.as_ref()).unwrap_or_else(|| &self.loaded.as_ref().expect("loaded").src)
    }

    pub fn program(&self) -> Option<&ir::Program> {
        self.kept.as_ref().map(|k| &k.p)
    }

    /// Loads and checks the whole program, showing its errors and warnings. False if it has
    /// errors; it is loaded either way, for the files to watch.
    pub fn full(&mut self, file: &str) -> bool {
        // The checker goes first: it borrows the trees given away here.
        self.ckr = None;
        if let Some(l) = self.loaded.take() {
            donate(*l);
        }
        self.reset();
        let t = std::time::Instant::now();
        crate::modules::DEV_ROOM.with(|d| d.set(true));
        let l = Box::new(crate::load(file));
        crate::modules::DEV_ROOM.with(|d| d.set(false));
        self.load_time = t.elapsed();
        if !l.diags.is_empty() {
            let mut d = l.diags.clone();
            crate::diag::normalize(&mut d);
            show(&l.src, &d);
            self.loaded = Some(l);
            return false;
        }
        let lr: &'static Loaded = unsafe { forever(l.as_ref()) };
        self.loaded = Some(l);
        let mut ckr = Checker::new(&lr.src);
        let ((p, diags), owned, needs) = ckr.run_keep(&lr.mods, false);
        show(&lr.src, &diags);
        let Some(p) = p else { return false };
        self.pre = Some(p.clone());
        self.kept = Some(crate::timings::time("mono", || crate::mono::monomorphize_keep(p)));
        self.needs = needs;
        self.warnings = owned;
        self.cur_ast = lr.mods.iter().map(|m| &m.ast as *const ast::Program).collect();
        self.module_file = lr.mods.iter().map(|m| m.ast.items.first().map(|i| lr.src.file_index(crate::check::item_span(i).lo))).collect();
        self.own_file = lr.src.files.iter().map(|f| !f.path.starts_with('<')).collect();
        for m in lr.mods.iter().filter(|m| m.root.as_os_str() != "<std>") {
            for &lo in &m.generated {
                self.own_file[lr.src.file_index(lo)] = true;
            }
        }
        self.ckr = Some(ckr);
        true
    }

    /// Takes in a change to the program's files without checking all of it again, if the
    /// change allows (see the top of this file).
    pub fn fast(&mut self, changed: &[PathBuf]) -> Fast {
        if self.ckr.is_none() || self.kept.is_none() {
            return Fast::Full("the program was not checked".into());
        }
        if self.fast_runs >= FAST_RUNS || self.srcs.iter().map(|s| s.text.len()).sum::<usize>() > KEPT_TEXT {
            return Fast::Full("many changes were checked one by one".into());
        }
        let [path] = changed else { return Fast::Full("several files changed".into()) };
        let t = std::time::Instant::now();
        let canon = |p: &Path| p.canonicalize().unwrap_or(p.to_path_buf());
        let target = canon(path);
        let src = self.src();
        let Some(fi) = src.files.iter().position(|f| !f.path.starts_with('<') && canon(Path::new(&f.path)) == target) else {
            return Fast::Full("a file that is not a source file changed".into());
        };
        let Ok(new_file) = std::fs::read_to_string(path) else { return Fast::Full("the file could not be read".into()) };
        let base = src.files[fi].base;
        let old_file = src.file_text(fi);
        if old_file == new_file {
            return Fast::Same;
        }
        let Some(m) = self.module_file.iter().position(|f| *f == Some(fi)) else { return Fast::Full("the file had no declarations".into()) };
        // Where the file differs: the same before `p`, and in the last `s` bytes.
        let (ob, nb) = (old_file.as_bytes(), new_file.as_bytes());
        let p = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
        let most = ob.len().min(nb.len()) - p;
        let s = ob.iter().rev().zip(nb.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
        let (fdelta, fohi) = (nb.len() as i64 - ob.len() as i64, ob.len() - s);
        // The same in the text that was checked, which has room after each function's body
        // (`Source::pad_last_file`). A change that fits in the room after the body it is in
        // takes some of it, and what follows keeps its offsets.
        let old_pads = &src.files[fi].pads;
        let at = |raw: usize| raw + old_pads.iter().enumerate().take_while(|(k, (o, _))| *o - old_pads[..*k].iter().map(|x| x.1).sum::<usize>() <= raw).map(|(_, x)| x.1).sum::<usize>();
        let old = &src.text[base..base + src.files[fi].len];
        let (plo, pohi) = (at(p), at(fohi));
        let mut pads = old_pads.clone();
        let new_mid = &new_file[p..(fohi as i64 + fdelta) as usize];
        let mut new_text = String::with_capacity(old.len() + new_mid.len());
        new_text.push_str(&old[..plo]);
        new_text.push_str(new_mid);
        let next = pads.iter().position(|&(o, _)| o >= pohi);
        let fits = pohi - plo == fohi - p && next.is_some_and(|k| pads[k].1 as i64 - fdelta >= 1);
        let delta = if fits {
            let k = next.unwrap();
            let (o, n) = pads[k];
            new_text.push_str(&old[pohi..o]);
            let n2 = (n as i64 - fdelta) as usize;
            new_text.extend(std::iter::repeat(' ').take(n2));
            new_text.push_str(&old[o + n..]);
            pads[k] = ((o as i64 + fdelta) as usize, n2);
            0
        } else {
            new_text.push_str(&old[pohi..]);
            for x in pads.iter_mut().filter(|x| x.0 >= pohi) {
                x.0 = (x.0 as i64 + fdelta) as usize;
            }
            fdelta
        };
        let Some(nsrc) = src.with_file_text(fi, &new_text, pads) else { return Fast::Full("the file grew past the room left for it".into()) };
        let nsrc = Box::new(nsrc);
        let (mut prog, mut errs) = crate::parser::parse_recovering(&nsrc.text, base, base + new_text.len());
        crate::targets::filter(&mut prog, &mut errs);
        if !errs.is_empty() {
            return Fast::Full("the file has syntax errors".into());
        }
        let old_ast: &'static ast::Program = unsafe { &*self.cur_ast[m] };
        if old_ast.items.len() != prog.items.len() {
            return Fast::Full("a declaration was added or removed".into());
        }
        // The methods written for component types (`components.rs`) go after the type's own.
        for (o, n) in old_ast.items.iter().zip(prog.items.iter_mut()) {
            if let (ast::Item::Struct(a), ast::Item::Struct(b)) = (o, n) {
                if a.methods.len() > b.methods.len() {
                    let extra: Vec<ast::FnDecl> = a.methods[b.methods.len()..].to_vec();
                    b.methods.extend(extra);
                }
            }
        }
        // The changed text, in the combined text: `lo..ohi` before, `lo..nhi` now.
        let (lo, ohi, nhi) = ((base + plo) as u32, (base + pohi) as u32, (base as i64 + pohi as i64 + fdelta) as u32);
        // The change must be inside one function's body: then every declaration is as it
        // was, and only that body's code is new.
        let mut found: Option<(&ast::FnDecl, &ast::FnDecl)> = None;
        for (o, n) in old_ast.items.iter().zip(&prog.items) {
            let pairs: Vec<(&ast::FnDecl, &ast::FnDecl)> = match (o, n) {
                (ast::Item::Fn(a), ast::Item::Fn(b)) => vec![(a, b)],
                (ast::Item::Struct(a), ast::Item::Struct(b)) if a.methods.len() == b.methods.len() => a.methods.iter().zip(&b.methods).collect(),
                (ast::Item::Enum(a), ast::Item::Enum(b)) if a.methods.len() == b.methods.len() => a.methods.iter().zip(&b.methods).collect(),
                _ if std::mem::discriminant(o) == std::mem::discriminant(n) => vec![],
                _ => return Fast::Full("a declaration changed".into()),
            };
            for (a, b) in pairs {
                let (ab, bb) = (a.body.span, b.body.span);
                if ab.lo < lo && ohi < ab.hi && bb.lo == ab.lo && nhi < bb.hi && bb.hi as i64 == ab.hi as i64 + fdelta {
                    found = Some((a, b));
                }
            }
        }
        let Some((od, _)) = found else { return Fast::Full("a declaration changed".into()) };
        // What is written after the change moved: an import is known by where it is, and a
        // default value or a constant is checked where it is used.
        let mut wide = false;
        if delta != 0 {
            for item in &old_ast.items {
                let after = |sp: Span| sp.lo >= ohi;
                let fn_defaults = |f: &ast::FnDecl| after(f.span) && f.params.iter().any(|p| p.default.is_some());
                match item {
                    ast::Item::Import(i) if after(i.span) => return Fast::Full("an import moved".into()),
                    ast::Item::Const(c) if after(c.name.span) => wide = true,
                    ast::Item::Fn(f) => wide |= fn_defaults(f),
                    ast::Item::Struct(st) => wide |= st.fields.iter().any(|f| f.default.as_ref().is_some_and(|d| after(d.span))) || st.methods.iter().any(fn_defaults),
                    ast::Item::Enum(e) => wide |= e.methods.iter().any(fn_defaults),
                    ast::Item::Interface(i) => wide |= after(i.name.span) || i.methods.iter().any(fn_defaults),
                    _ => {}
                }
            }
        }
        let ckr = self.ckr.as_mut().unwrap();
        let kept = self.kept.as_mut().unwrap();
        let Some(fid) = (0..ckr.fn_count()).find(|&i| ckr.fn_decl(i).is_some_and(|d| std::ptr::eq(d, od))) else {
            return Fast::Full("the changed function was not found".into());
        };
        if ckr.fn_is_generic(fid) {
            return Fast::Full("a generic function changed".into());
        }
        if ckr.fn_is_special(fid) {
            return Fast::Full("an `extern` or `@export` function changed".into());
        }
        if kept.p.main == Some(fid) {
            return Fast::Full("`main` changed".into());
        }
        // From here on the checker reads the new text: whatever happens, the next check is
        // of the whole program unless this one succeeds.
        self.fast_runs += 1;
        let nast = Box::new(prog);
        let (src_ref, ast_ref): (&'static Source, &'static ast::Program) = unsafe { (forever(nsrc.as_ref()), forever(nast.as_ref())) };
        self.srcs.push(nsrc);
        self.asts.push(nast);
        self.cur_ast[m] = ast_ref;
        ckr.set_source(src_ref);
        ckr.rebind(old_ast, ast_ref);
        self.load_time = t.elapsed();
        let t = std::time::Instant::now();
        let fids: Vec<usize> = if delta == 0 {
            vec![fid]
        } else {
            (0..ckr.fn_count())
                .filter(|&i| {
                    if i == fid {
                        return true;
                    }
                    if !ckr.fn_has_body(i) {
                        return false;
                    }
                    let at = ckr.fn_span(i);
                    if wide {
                        self.own_file.get(src_ref.file_index(at.lo)).copied().unwrap_or(false)
                    } else {
                        src_ref.file_index(at.lo) == fi && at.lo >= lo
                    }
                })
                .collect()
        };
        let r = crate::timings::time("check", || ckr.recheck(&fids));
        if let Some(why) = r.refused {
            self.ckr = None;
            return Fast::Full(why);
        }
        if !r.errors.is_empty() {
            self.ckr = None;
            return Fast::Full("the change has errors".into());
        }
        let pre = self.pre.as_mut().unwrap();
        for (cid, f) in &r.fns {
            if *cid < pre.fns.len() {
                pre.fns[*cid] = f.clone();
            } else if *cid == pre.fns.len() {
                pre.fns.push(f.clone());
            } else {
                self.ckr = None;
                return Fast::Full("a closure was not checked".into());
            }
        }
        let cids: Vec<usize> = r.fns.iter().map(|x| x.0).collect();
        let mut errs = crate::timings::time("moves", || crate::moves::check_fns(pre, src_ref, &cids));
        if let Some(needs) = &self.needs {
            errs.extend(crate::timings::time("typeargs", || crate::typeargs::check_sites(pre, needs, &cids, &ckr.type_names())));
        }
        if !errs.is_empty() {
            self.ckr = None;
            return Fast::Full("the change has errors".into());
        }
        let done: HashSet<usize> = fids.iter().copied().collect();
        self.warnings.retain(|(o, _)| !done.contains(o));
        // As for the whole program, none from the methods written for component types.
        self.warnings.extend(r.warnings.into_iter().filter(|(_, d)| {
            let path = src_ref.path_of(d.span.lo);
            !path.starts_with('<') || path.starts_with("<std>")
        }));
        let mut ws: Vec<Diagnostic> = self.warnings.iter().map(|(_, d)| d.clone()).collect();
        crate::diag::normalize(&mut ws);
        show(src_ref, &ws);
        let counts = (kept.p.structs.len(), kept.p.enums.len(), kept.p.vtables.len());
        let ids = crate::timings::time("mono", || kept.update(r.fns));
        if (kept.p.structs.len(), kept.p.enums.len(), kept.p.vtables.len()) != counts {
            self.ckr = None;
            return Fast::Full("the change uses a type in a way the program did not before".into());
        }
        self.check_time = t.elapsed();
        Fast::Changed(ids)
    }
}

/// Hands the standard library's trees to the next load (`modules::REUSE`), which takes those
/// whose text and offset are the same instead of parsing them again. Not the program's own
/// files, which have room in them, nor the trees the compiler wrote into (components' methods,
/// Objective-C classes), which the next load writes again.
fn donate(l: Loaded) {
    if !l.diags.is_empty() {
        return;
    }
    let Loaded { src, mods, .. } = l;
    crate::modules::REUSE.with(|r| {
        let mut r = r.borrow_mut();
        r.clear();
        for m in mods {
            let Some(first) = m.ast.items.first() else { continue };
            let file = &src.files[src.file_index(crate::check::item_span(first).lo)];
            if !file.path.starts_with('<') || !m.generated.is_empty() {
                continue;
            }
            let inside = |sp: Span| (sp.lo as usize) >= file.base && (sp.hi as usize) <= file.base + file.len;
            if m.ast.items.iter().any(|it| !inside(crate::check::item_span(it)) || matches!(it, ast::Item::Struct(st) if st.methods.iter().any(|f| !inside(f.span)))) {
                continue;
            }
            let text = src.text[file.base..file.base + file.len].to_string();
            r.insert(file.path.clone(), crate::modules::Parsed { base: file.base, text, ast: m.ast });
        }
    });
}

/// Errors and warnings as `uni run` shows them: not the standard library's warnings.
fn show(src: &Source, diags: &[Diagnostic]) {
    let paint = crate::ui::Paint::of(crate::ui::Stream::Err);
    let texts: Vec<(String, bool)> = diags.iter().filter(|d| !d.warning || !src.path_of(d.span.lo).starts_with("<std>")).map(|d| (crate::diag::render(src, d, &paint), d.warning)).collect();
    crate::print_diags(&texts);
}
