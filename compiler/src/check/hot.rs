//! For `uni dev` (`reload.rs`): a file that changed only inside function bodies is checked
//! again body by body, against what the checker learnt of the rest of the program the last
//! time it checked all of it.

use super::*;

/// What checking some bodies again gave.
pub struct Rechecked {
    /// Each function checked again, and each closure made in one, with its id.
    pub fns: Vec<(usize, ir::Function)>,
    pub errors: Vec<Diagnostic>,
    /// The warnings, each with the function whose body gave it.
    pub warnings: Vec<(usize, Diagnostic)>,
    /// Why the program as a whole may have changed, so that it must be checked whole.
    pub refused: Option<String>,
}

impl<'a> Checker<'a> {
    /// The source the next checks read: the program's text with a changed file's new text in
    /// its place.
    pub fn set_source(&mut self, src: &'a Source) {
        self.src = src;
    }

    pub fn fn_count(&self) -> usize {
        self.fns.len()
    }

    /// The declaration a function was checked from, if it was written as one (not a closure).
    pub fn fn_decl(&self, fid: usize) -> Option<&'a ast::FnDecl> {
        self.fns[fid].decl
    }

    /// Where a function is written (its name), and whether it has a body of its own to check:
    /// a closure's is checked with the function it is in.
    pub fn fn_span(&self, fid: usize) -> Span {
        self.fns[fid].span
    }

    pub fn fn_has_body(&self, fid: usize) -> bool {
        self.fns[fid].body.is_some()
    }

    pub fn fn_is_generic(&self, fid: usize) -> bool {
        !self.fns[fid].tparams.is_empty()
    }

    pub fn fn_is_special(&self, fid: usize) -> bool {
        let f = &self.fns[fid];
        f.is_extern || f.export.is_some() || f.test_name.is_some()
    }

    /// Points everything checked from `old`, a file's tree, at `new`: the same file parsed
    /// again after a change that left every declaration as it was, so that what is read of
    /// them from now on (default values, positions) is the new file's.
    pub fn rebind(&mut self, old: &'a ast::Program, new: &'a ast::Program) {
        let mut fns: HashMap<*const ast::FnDecl, &'a ast::FnDecl> = HashMap::new();
        let mut structs: HashMap<*const ast::StructDecl, &'a ast::StructDecl> = HashMap::new();
        let mut enums: HashMap<*const ast::EnumDecl, &'a ast::EnumDecl> = HashMap::new();
        let mut ifaces: HashMap<*const ast::InterfaceDecl, &'a ast::InterfaceDecl> = HashMap::new();
        let mut consts: HashMap<*const ast::ConstDecl, &'a ast::ConstDecl> = HashMap::new();
        let mut aliases: HashMap<*const ast::AliasDecl, &'a ast::AliasDecl> = HashMap::new();
        let mut bodies: HashMap<*const ast::Block, (&'a ast::Block, Span)> = HashMap::new();
        let mut bounds: HashMap<*const [ast::TypeExpr], (&'a [ast::TypeExpr], Span)> = HashMap::new();
        let mut generics = |a: &'a [ast::Generic], b: &'a [ast::Generic]| {
            for (x, y) in a.iter().zip(b) {
                bounds.insert(x.bounds.as_slice() as *const _, (y.bounds.as_slice(), y.name.span));
            }
        };
        for (o, n) in old.items.iter().zip(&new.items) {
            match (o, n) {
                (ast::Item::Fn(a), ast::Item::Fn(b)) => {
                    fns.insert(a, b);
                    generics(&a.generics, &b.generics);
                }
                (ast::Item::Struct(a), ast::Item::Struct(b)) => {
                    structs.insert(a, b);
                    generics(&a.generics, &b.generics);
                    for (x, y) in a.methods.iter().zip(&b.methods) {
                        fns.insert(x, y);
                        generics(&x.generics, &y.generics);
                    }
                }
                (ast::Item::Enum(a), ast::Item::Enum(b)) => {
                    enums.insert(a, b);
                    generics(&a.generics, &b.generics);
                    for (x, y) in a.methods.iter().zip(&b.methods) {
                        fns.insert(x, y);
                        generics(&x.generics, &y.generics);
                    }
                }
                (ast::Item::Interface(a), ast::Item::Interface(b)) => {
                    ifaces.insert(a, b);
                    generics(&a.generics, &b.generics);
                }
                (ast::Item::Const(a), ast::Item::Const(b)) => {
                    consts.insert(a, b);
                }
                (ast::Item::Alias(a), ast::Item::Alias(b)) => {
                    aliases.insert(a, b);
                    generics(&a.generics, &b.generics);
                }
                (ast::Item::Test(a), ast::Item::Test(b)) => {
                    bodies.insert(&a.body, (&b.body, b.span));
                }
                _ => {}
            }
        }
        for f in &mut self.fns {
            if let Some(d) = f.decl {
                let Some(&n) = fns.get(&(d as *const _)) else { continue };
                f.decl = Some(n);
                f.body = Some(&n.body);
                f.span = n.name.span;
                f.ret_span = n.ret.as_ref().map(|t| t.span());
                for (p, q) in f.params.iter_mut().zip(&n.params) {
                    p.span = q.span;
                    p.name_span = q.name.span;
                    p.default = q.default.as_ref();
                }
            } else if let Some(b) = f.body {
                if let Some(&(nb, span)) = bodies.get(&(b as *const _)) {
                    f.body = Some(nb);
                    f.span = span;
                }
            }
        }
        for s in &mut self.structs {
            let Some(&n) = structs.get(&(s.decl as *const _)) else { continue };
            s.decl = n;
            s.span = n.name.span;
            if s.fields.len() == n.fields.len() {
                for (f, g) in s.fields.iter_mut().zip(&n.fields) {
                    f.span = g.name.span;
                    f.ty_span = g.ty.span();
                    f.default = g.default.as_ref();
                }
            }
        }
        for e in &mut self.enums {
            let Some(&n) = enums.get(&(e.decl as *const _)) else { continue };
            e.decl = n;
            e.span = n.name.span;
            for (v, w) in e.variants.iter_mut().zip(&n.variants) {
                v.span = w.name.span;
                for (f, g) in v.fields.iter_mut().zip(&w.fields) {
                    f.span = g.name.span;
                    f.ty_span = g.ty.span();
                }
            }
        }
        for i in &mut self.ifaces {
            let Some(&n) = ifaces.get(&(i.decl as *const _)) else { continue };
            i.decl = n;
            i.span = n.name.span;
            for (m, d) in i.methods.iter_mut().zip(&n.methods) {
                m.span = d.name.span;
                m.defaults = d.params.iter().skip(1).map(|p| p.default.as_ref()).collect();
            }
        }
        for c in &mut self.consts {
            if let Some(&n) = consts.get(&(c.decl as *const _)) {
                c.decl = n;
                c.span = n.name.span;
            }
        }
        for a in &mut self.aliases {
            if let Some(&n) = aliases.get(&(a.0 as *const _)) {
                a.0 = n;
            }
        }
        for t in &mut self.tparams {
            if let Some(&(b, span)) = bounds.get(&(t.decl as *const _)) {
                t.decl = b;
                t.span = span;
            }
        }
    }

    /// Checks the bodies of `fids` again, as `run_keep` checked them, with the rest of the
    /// program as it was. The program's checks that look at every body (E0409) are made
    /// again with the new ones.
    pub fn recheck(&mut self, fids: &[usize]) -> Rechecked {
        let n0 = self.fns.len();
        let counts = (self.structs.len(), self.enums.len(), self.ifaces.len(), self.consts.len(), self.uses_async);
        self.diags.clear();
        self.warnings.clear();
        self.warning_fids.clear();
        self.out = (0..n0).map(|_| None).collect();
        let set: HashSet<usize> = fids.iter().copied().collect();
        self.placed_by.retain(|(f, _)| !set.contains(f));
        self.prop_writes_by.retain(|(f, ..)| !set.contains(f));
        for &fid in fids {
            self.check_fn(fid);
        }
        self.cur_fid = usize::MAX;
        self.placed = self.placed_by.iter().map(|(_, s)| *s).collect();
        self.prop_writes = self.prop_writes_by.iter().map(|(_, span, s, f)| (*span, *s, *f)).collect();
        self.report_prop_writes();
        let now = (self.structs.len(), self.enums.len(), self.ifaces.len(), self.consts.len(), self.uses_async);
        let refused = if now.0 != counts.0 || now.1 != counts.1 {
            Some("a body uses a generic type with type arguments it had not been used with".to_string())
        } else if now != counts {
            Some("the program as a whole changed".to_string())
        } else {
            None
        };
        let mut out = std::mem::take(&mut self.out);
        let mut fns = vec![];
        for &fid in fids {
            if let Some(f) = out[fid].take() {
                fns.push((fid, f));
            }
        }
        for (c, f) in out.into_iter().enumerate().skip(n0) {
            if let Some(f) = f {
                fns.push((c, f));
            }
        }
        let warnings = std::mem::take(&mut self.warning_fids).into_iter().zip(std::mem::take(&mut self.warnings)).collect();
        Rechecked { fns, errors: std::mem::take(&mut self.diags), warnings, refused }
    }

    /// The names types are shown with, for `typeargs.rs`.
    pub fn type_names(&self) -> crate::typeargs::Names {
        crate::typeargs::Names {
            structs: self.structs.iter().map(|s| s.name.clone()).collect(),
            enums: self.enums.iter().map(|e| e.name.clone()).collect(),
            params: self.tparams.iter().map(|t| t.name.clone()).collect(),
            ifaces: self.ifaces.iter().map(|i| i.name.clone()).collect(),
        }
    }
}
