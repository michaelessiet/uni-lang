//! Monomorphization: every generic function and struct is copied once per set of type
//! arguments it is used with, so the C generator only ever sees concrete types (SPEC.md
//! section 11: "compiled separately for each set of type arguments").

use std::collections::HashMap;

use crate::ast::ParamMode;
use crate::codegen::{pass_by_value, Layouts};
use crate::ir::{self, Coerce, ExprKind as K, FnId, LocalKind, Program};
use crate::types::Ty;

struct Mono {
    p: Program,
    fn_inst: HashMap<(FnId, Vec<Ty>), FnId>,
    struct_inst: HashMap<(usize, Vec<Ty>), usize>,
    enum_inst: HashMap<(usize, Vec<Ty>), usize>,
    fn_subst: HashMap<FnId, HashMap<u32, Ty>>,
    queue: Vec<FnId>,
    vtables: HashMap<(Ty, usize), Vec<FnId>>,
}

pub fn monomorphize(p: Program) -> Program {
    monomorphize_keep(p).p
}

/// A monomorphized program with what was worked out to make it, which `uni dev` keeps to
/// put the checker's new versions of some functions in (`reload.rs`).
pub struct Kept {
    pub p: Program,
    fn_inst: HashMap<(FnId, Vec<Ty>), FnId>,
    struct_inst: HashMap<(usize, Vec<Ty>), usize>,
    enum_inst: HashMap<(usize, Vec<Ty>), usize>,
    fn_subst: HashMap<FnId, HashMap<u32, Ty>>,
    vtables: HashMap<(Ty, usize), Vec<FnId>>,
    /// The checker's functions are the program's first `base`; those it made since (the
    /// closures of changed bodies) are elsewhere, here.
    base: usize,
    moved: HashMap<FnId, FnId>,
}

impl Kept {
    /// The program's id of the checker's function `cid`.
    pub fn id_of(&self, cid: FnId) -> FnId {
        if cid < self.base {
            cid
        } else {
            self.moved.get(&cid).copied().unwrap_or(usize::MAX)
        }
    }

    /// Puts in new versions of functions, by the checker's ids: what they call is
    /// instantiated as for the rest of the program, and a generic one's instances are made
    /// again from it. The program's ids of the functions whose code may differ from before:
    /// these, and the instances made for them.
    pub fn update(&mut self, fns: Vec<(FnId, ir::Function)>) -> Vec<FnId> {
        let before = self.p.fns.len();
        let (structs0, enums0) = (self.p.structs.len(), self.p.enums.len());
        let mut ids = vec![];
        // Ids for the new closures first, which the bodies refer to.
        for (cid, f) in &fns {
            if *cid >= self.base && !self.moved.contains_key(cid) {
                let id = self.p.fns.len();
                self.p.fns.push(f.clone());
                self.moved.insert(*cid, id);
            }
        }
        let p = std::mem::replace(&mut self.p, empty_program());
        let mut m = Mono {
            p,
            fn_inst: std::mem::take(&mut self.fn_inst),
            struct_inst: std::mem::take(&mut self.struct_inst),
            enum_inst: std::mem::take(&mut self.enum_inst),
            fn_subst: std::mem::take(&mut self.fn_subst),
            queue: vec![],
            vtables: std::mem::take(&mut self.vtables),
        };
        let vt0: std::collections::HashSet<(Ty, usize)> = m.vtables.keys().cloned().collect();
        // Generic functions first, so that their instances are made from the new versions.
        let mut fns = fns;
        fns.sort_by_key(|(cid, f)| (f.tparams.is_empty(), *cid));
        for (cid, mut f) in fns {
            let id = self.id_of(cid);
            let base = self.base;
            let moved = &self.moved;
            let remap = |x: &mut FnId| {
                if *x >= base {
                    if let Some(&to) = moved.get(x) {
                        *x = to;
                    }
                }
            };
            ir::walk_block_mut(&mut f.body, &mut |e: &mut ir::Expr| match &mut e.kind {
                K::Call(callee, ..) | K::FnRef(callee, _) | K::CFnRef(callee) => remap(callee),
                K::Closure(c) => remap(&mut c.fid),
                _ => {}
            });
            let generic = !f.tparams.is_empty();
            m.p.fns[id] = f;
            if generic {
                let mut insts: Vec<FnId> = m.fn_inst.iter().filter(|((t, _), _)| *t == id).map(|(_, &i)| i).collect();
                insts.sort_unstable();
                for i in insts {
                    let mut g = m.p.fns[id].clone();
                    g.c_name = m.p.fns[i].c_name.clone();
                    g.tparams = vec![];
                    m.p.fns[i] = g;
                    m.queue.push(i);
                    ids.push(i);
                }
            } else {
                m.rewrite(id, &HashMap::new());
            }
            ids.push(id);
        }
        finish(&mut m);
        let mut vt: Vec<(Ty, usize, Vec<FnId>)> = m.vtables.iter().filter(|(k, _)| !vt0.contains(*k)).map(|((t, i), fs)| (t.clone(), *i, fs.clone())).collect();
        vt.sort_by_key(|v| v.2.first().copied().unwrap_or(0));
        m.p.vtables.extend(vt);
        let made: Vec<FnId> = (before..m.p.fns.len()).collect();
        let names: Vec<(usize, String)> = (structs0..m.p.structs.len()).map(|i| (i, struct_c_name(&m.p, i))).collect();
        for (i, n) in names {
            m.p.structs[i].c_name = n;
        }
        let names: Vec<(usize, String)> = (enums0..m.p.enums.len()).map(|i| (i, enum_c_name(&m.p, i))).collect();
        for (i, n) in names {
            m.p.enums[i].name = n;
        }
        ids.extend(made);
        let layouts = layouts_of(&m.p);
        for &id in &ids {
            set_by_ref(&mut m.p.fns[id], &layouts);
        }
        self.p = m.p;
        self.fn_inst = m.fn_inst;
        self.struct_inst = m.struct_inst;
        self.enum_inst = m.enum_inst;
        self.fn_subst = m.fn_subst;
        self.vtables = m.vtables;
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

fn empty_program() -> Program {
    Program {
        structs: vec![],
        enums: vec![],
        fns: vec![],
        tests: vec![],
        skip_waits: vec![],
        benches: vec![],
        main: None,
        interfaces: vec![],
        param_names: vec![],
        vtables: vec![],
        method_targs: HashMap::new(),
        uses_async: false,
        c_headers: vec![],
        c_links: vec![],
        c_records: HashMap::new(),
        c_fn_params: HashMap::new(),
    }
}

/// As `monomorphize`, keeping what `Kept::update` needs.
pub fn monomorphize_keep(p: Program) -> Kept {
    let base = p.fns.len();
    let mut m = Mono { p, fn_inst: HashMap::new(), struct_inst: HashMap::new(), enum_inst: HashMap::new(), fn_subst: HashMap::new(), queue: vec![], vtables: HashMap::new() };
    for (id, e) in m.p.enums.iter().enumerate() {
        if let Some((t, args)) = &e.template {
            if *t != id {
                m.enum_inst.insert((*t, args.clone()), id);
            }
        }
    }
    for (id, s) in m.p.structs.iter().enumerate() {
        if let Some((t, args)) = &s.template {
            if *t != id {
                m.struct_inst.insert((*t, args.clone()), id);
            }
        }
    }
    for f in 0..m.p.fns.len() {
        if m.p.fns[f].tparams.is_empty() {
            m.rewrite(f, &HashMap::new());
        }
    }
    finish(&mut m);
    let mut vt: Vec<(Ty, usize, Vec<FnId>)> = m.vtables.iter().map(|((t, i), fs)| (t.clone(), *i, fs.clone())).collect();
    vt.sort_by_key(|v| v.2.first().copied().unwrap_or(0));
    m.p.vtables = vt;
    finalize(&mut m.p);
    Kept { p: m.p, fn_inst: m.fn_inst, struct_inst: m.struct_inst, enum_inst: m.enum_inst, fn_subst: m.fn_subst, vtables: m.vtables, base, moved: HashMap::new() }
}

/// Instantiates what is waiting, and the methods the generated code calls of every type,
/// until nothing new appears.
fn finish(m: &mut Mono) {
    // Instantiating functions can make new struct instances, whose `display` methods are
    // instantiated in turn, until nothing new appears.
    loop {
        while let Some(f) = m.queue.pop() {
            let subst = m.fn_subst[&f].clone();
            m.rewrite(f, &subst);
        }
        let mut added = false;
        // `drop`, and the `copy` that goes with it, are called by the generated code.
        for id in 0..m.p.structs.len() {
            if m.p.structs[id].has_drop() && m.p.structs[id].drop_fn.is_none() && !m.p.structs[id].is_abstract() {
                m.p.structs[id].drop_fn = m.method_of(&Ty::Struct(id), "drop");
                m.p.structs[id].copy_fn = m.method_of(&Ty::Struct(id), "copy");
                added = true;
            }
        }
        for id in 0..m.p.enums.len() {
            if m.p.enums[id].has_drop() && m.p.enums[id].drop_fn.is_none() && !m.p.enums[id].is_abstract() {
                m.p.enums[id].drop_fn = m.method_of(&Ty::Enum(id), "drop");
                m.p.enums[id].copy_fn = m.method_of(&Ty::Enum(id), "copy");
                added = true;
            }
        }
        for id in 0..m.p.structs.len() {
            if m.p.structs[id].display && m.p.structs[id].display_fn.is_none() && !m.p.structs[id].is_abstract() {
                let f = m.method_of(&Ty::Struct(id), "display");
                m.p.structs[id].display_fn = f;
                added = true;
            }
        }
        for id in 0..m.p.enums.len() {
            if m.p.enums[id].display && m.p.enums[id].display_fn.is_none() && !m.p.enums[id].is_abstract() {
                let f = m.method_of(&Ty::Enum(id), "display");
                m.p.enums[id].display_fn = f;
                added = true;
            }
        }
        if !added && m.queue.is_empty() {
            break;
        }
    }
}

fn mangle(p: &Program, t: &Ty) -> String {
    match t {
        Ty::Int(k) => k.name().into(),
        Ty::F32 => "f32".into(),
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Char => "char".into(),
        Ty::Str => "str".into(),
        Ty::String => "String".into(),
        Ty::Error => "Error".into(),
        Ty::Slice(e) => format!("Slice_{}", mangle(p, e)),
        Ty::Array(e, n) => format!("Arr{}_{}", n, mangle(p, e)),
        Ty::List(e) => format!("List_{}", mangle(p, e)),
        Ty::Boxed(e) => format!("Box_{}", mangle(p, e)),
        Ty::Option(e) => format!("Opt_{}", mangle(p, e)),
        Ty::Result(a, b) => format!("Res_{}_{}", mangle(p, a), mangle(p, b)),
        Ty::Tuple(ts) => format!("Tup{}_{}", ts.len(), ts.iter().map(|t| mangle(p, t)).collect::<Vec<_>>().join("_")),
        Ty::Struct(id) => struct_c_name(p, *id),
        Ty::Enum(id) => enum_c_name(p, *id),
        Ty::Any(i) => format!("any_{}", p.interfaces[*i].name),
        Ty::Param(n) => format!("P{}", n),
        Ty::Shared(e, _) => format!("Rc_{}", mangle(p, e)),
        Ty::Weak(e, _) => format!("Wk_{}", mangle(p, e)),
        Ty::Task(e) => format!("Task_{}", mangle(p, e)),
        Ty::Mutex(e) => format!("Mutex_{}", mangle(p, e)),
        Ty::Channel(e) => format!("Chan_{}", mangle(p, e)),
        Ty::RwLock(e) => format!("RwLock_{}", mangle(p, e)),
        Ty::Atomic(e) => format!("Atomic_{}", mangle(p, e)),
        Ty::Map(k, v) => format!("Map_{}_{}", mangle(p, k), mangle(p, v)),
        Ty::Set(e) => format!("Set_{}", mangle(p, e)),
        Ty::Ptr(e) => format!("Ptr_{}", mangle(p, e)),
        Ty::Arena => "Arena".into(),
        Ty::CNamed(n) => format!("C_{}", n.replace(' ', "_")),
        Ty::CString => "CString".into(),
        Ty::Fn(ps, r, m) => format!("Fn{}_{}{}_{}", ps.len(), m.mangle(), ps.iter().map(|t| mangle(p, t)).collect::<Vec<_>>().join("_"), mangle(p, r)),
        Ty::CFn(ps, r) => format!("CFn{}_{}_{}", ps.len(), ps.iter().map(|t| mangle(p, t)).collect::<Vec<_>>().join("_"), mangle(p, r)),
        _ => "void".into(),
    }
}

/// `Tree<i64>` becomes `Tree_i64`.
pub fn enum_c_name(p: &Program, id: usize) -> String {
    let e = &p.enums[id];
    match &e.template {
        Some((t, args)) if *t != id => format!("{}_{}", p.enums[*t].name, args.iter().map(|a| mangle(p, a)).collect::<Vec<_>>().join("_")),
        _ => e.name.clone(),
    }
}

/// `Stack<String>` becomes `Stack_String`.
pub fn struct_c_name(p: &Program, id: usize) -> String {
    let s = &p.structs[id];
    match &s.template {
        // The template's C name already carries its module's prefix.
        Some((t, args)) if *t != id => format!("{}_{}", p.structs[*t].c_name, args.iter().map(|a| mangle(p, a)).collect::<Vec<_>>().join("_")),
        _ => s.c_name.clone(),
    }
}

fn finalize(p: &mut Program) {
    let names: Vec<String> = (0..p.structs.len()).map(|i| struct_c_name(p, i)).collect();
    for (s, n) in p.structs.iter_mut().zip(names) {
        s.c_name = n;
    }
    let names: Vec<String> = (0..p.enums.len()).map(|i| enum_c_name(p, i)).collect();
    for (e, n) in p.enums.iter_mut().zip(names) {
        e.name = n;
    }
    let layouts = layouts_of(p);
    for f in &mut p.fns {
        set_by_ref(f, &layouts);
    }
}

fn layouts_of(p: &Program) -> Layouts {
    Layouts {
        structs: p.structs.iter().map(|s| s.fields.iter().map(|f| f.ty.clone()).collect()).collect(),
        enums: p.enums.iter().map(|e| e.variants.iter().map(|v| v.fields.iter().map(|f| f.ty.clone()).collect()).collect()).collect(),
    }
}

/// Which of a function's parameters are passed by address.
fn set_by_ref(f: &mut ir::Function, layouts: &Layouts) {
    {
        if !f.tparams.is_empty() {
            return;
        }
        let ret_ref = f.ret_ref;
        // A task keeps copies of its arguments, and C passes them by value.
        let by_value = f.is_async || f.is_extern;
        let closure = f.closure.is_some();
        for &id in &f.params.clone() {
            let l = &mut f.locals[id];
            l.by_ref = match l.kind {
                _ if by_value => false,
                // Closures take their arguments as their `fn` type says, whatever calls them:
                // a `mut` one by address (set when the closure was checked), the rest by value.
                _ if closure => l.by_ref,
                LocalKind::Param(ParamMode::Mut) => true,
                // A returned view must point at the caller's data, so such parameters are passed by address.
                LocalKind::Param(ParamMode::Read) if ret_ref => !matches!(l.ty, Ty::Slice(_) | Ty::Str),
                LocalKind::Param(ParamMode::Read) => !pass_by_value(&l.ty, layouts),
                _ => false,
            };
        }
    }
}

impl Mono {
    fn subst(&mut self, t: &Ty, map: &HashMap<u32, Ty>) -> Ty {
        match t {
            Ty::Param(p) => map.get(p).cloned().unwrap_or_else(|| t.clone()),
            Ty::Slice(e) => Ty::Slice(Box::new(self.subst(e, map))),
            Ty::Array(e, n) => Ty::Array(Box::new(self.subst(e, map)), *n),
            Ty::List(e) => Ty::List(Box::new(self.subst(e, map))),
            Ty::Boxed(e) => Ty::Boxed(Box::new(self.subst(e, map))),
            Ty::Option(e) => Ty::Option(Box::new(self.subst(e, map))),
            Ty::Range(e) => Ty::Range(Box::new(self.subst(e, map))),
            Ty::Result(a, b) => Ty::Result(Box::new(self.subst(a, map)), Box::new(self.subst(b, map))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.subst(t, map)).collect()),
            Ty::Fn(ps, r, m) => crate::types::fn_ty(ps.iter().map(|t| self.subst(t, map)).collect(), self.subst(r, map), *m),
            Ty::Shared(e, m) => Ty::Shared(Box::new(self.subst(e, map)), *m),
            Ty::Weak(e, m) => Ty::Weak(Box::new(self.subst(e, map)), *m),
            Ty::Task(e) => Ty::Task(Box::new(self.subst(e, map))),
            Ty::Mutex(e) => Ty::Mutex(Box::new(self.subst(e, map))),
            Ty::Channel(e) => Ty::Channel(Box::new(self.subst(e, map))),
            Ty::RwLock(e) => Ty::RwLock(Box::new(self.subst(e, map))),
            Ty::Atomic(e) => Ty::Atomic(Box::new(self.subst(e, map))),
            Ty::Map(k, v) => Ty::Map(Box::new(self.subst(k, map)), Box::new(self.subst(v, map))),
            Ty::Set(e) => Ty::Set(Box::new(self.subst(e, map))),
            Ty::Ptr(e) => Ty::Ptr(Box::new(self.subst(e, map))),
            Ty::Struct(id) => match self.p.structs[*id].template.clone() {
                Some((tid, args)) if !map.is_empty() && args.iter().any(|a| a.has_params() || self.mentions_struct_params(a)) => {
                    let new: Vec<Ty> = args.iter().map(|a| self.subst(a, map)).collect();
                    Ty::Struct(self.struct_instance(tid, new))
                }
                _ => t.clone(),
            },
            Ty::Enum(id) => match self.p.enums[*id].template.clone() {
                Some((tid, args)) if !map.is_empty() && args.iter().any(|a| a.has_params() || self.mentions_struct_params(a)) => {
                    let new: Vec<Ty> = args.iter().map(|a| self.subst(a, map)).collect();
                    Ty::Enum(self.enum_instance(tid, new))
                }
                _ => t.clone(),
            },
            other => other.clone(),
        }
    }

    fn enum_instance(&mut self, tid: usize, args: Vec<Ty>) -> usize {
        let params = self.p.enums[tid].tparams.clone();
        if args.iter().zip(&params).all(|(a, p)| *a == Ty::Param(*p)) {
            return tid;
        }
        if let Some(&id) = self.enum_inst.get(&(tid, args.clone())) {
            return id;
        }
        let id = self.p.enums.len();
        self.enum_inst.insert((tid, args.clone()), id);
        let map: HashMap<u32, Ty> = params.iter().cloned().zip(args.iter().cloned()).collect();
        let template = self.p.enums[tid].clone();
        self.p.enums.push(ir::EnumDef {
            name: String::new(),
            template: Some((tid, args)),
            tparams: vec![],
            variants: vec![],
            methods: template.methods.clone(),
            display: template.display,
            display_fn: None,
            drop_fn: None,
            copy_fn: None,
        });
        let variants = template
            .variants
            .iter()
            .map(|v| ir::VariantDef { name: v.name.clone(), fields: v.fields.iter().map(|f| ir::Field { name: f.name.clone(), ty: self.subst(&f.ty, &map) }).collect() })
            .collect();
        self.p.enums[id].variants = variants;
        id
    }

    fn mentions_struct_params(&self, t: &Ty) -> bool {
        match t {
            Ty::Struct(id) => self.p.structs[*id].is_abstract(),
            Ty::Enum(id) => self.p.enums[*id].is_abstract(),
            Ty::Slice(e) | Ty::Array(e, _) | Ty::List(e) | Ty::Boxed(e) | Ty::Option(e) => self.mentions_struct_params(e),
            Ty::Result(a, b) => self.mentions_struct_params(a) || self.mentions_struct_params(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.mentions_struct_params(t)),
            _ => false,
        }
    }

    fn struct_instance(&mut self, tid: usize, args: Vec<Ty>) -> usize {
        let params = self.p.structs[tid].tparams.clone();
        if args.iter().zip(&params).all(|(a, p)| *a == Ty::Param(*p)) {
            return tid;
        }
        if let Some(&id) = self.struct_inst.get(&(tid, args.clone())) {
            return id;
        }
        let id = self.p.structs.len();
        self.struct_inst.insert((tid, args.clone()), id);
        let map: HashMap<u32, Ty> = params.iter().cloned().zip(args.iter().cloned()).collect();
        let template = self.p.structs[tid].clone();
        self.p.structs.push(ir::StructDef {
            name: template.name.clone(),
            c_name: String::new(),
            fields: vec![],
            template: Some((tid, args)),
            tparams: vec![],
            methods: template.methods.clone(),
            display: template.display,
            display_fn: None,
            drop_fn: None,
            copy_fn: None,
        });
        let fields = template.fields.iter().map(|f| ir::Field { name: f.name.clone(), ty: self.subst(&f.ty, &map) }).collect();
        self.p.structs[id].fields = fields;
        id
    }

    fn fn_instance(&mut self, fid: FnId, targs: Vec<Ty>) -> FnId {
        if targs.is_empty() {
            return fid;
        }
        if let Some(&id) = self.fn_inst.get(&(fid, targs.clone())) {
            return id;
        }
        let id = self.p.fns.len();
        self.fn_inst.insert((fid, targs.clone()), id);
        let mut f = self.p.fns[fid].clone();
        let map: HashMap<u32, Ty> = f.tparams.iter().cloned().zip(targs.iter().cloned()).collect();
        let suffix: Vec<String> = targs.iter().map(|t| mangle(&self.p, t)).collect();
        f.c_name = format!("{}__{}", f.c_name, suffix.join("_"));
        f.tparams = vec![];
        self.p.fns.push(f);
        self.fn_subst.insert(id, map);
        self.queue.push(id);
        id
    }

    /// The function implementing method `name` for a concrete type.
    fn method_of(&mut self, t: &Ty, name: &str) -> Option<FnId> {
        match t {
            Ty::Struct(id) => {
                let f = *self.p.structs[*id].methods.get(name)?;
                let mut targs = match &self.p.structs[*id].template {
                    Some((_, args)) => args.clone(),
                    None => vec![],
                };
                targs.extend(self.p.method_targs.get(&f).cloned().unwrap_or_default());
                Some(self.fn_instance(f, targs))
            }
            Ty::Enum(id) => {
                let f = *self.p.enums[*id].methods.get(name)?;
                let mut targs = match &self.p.enums[*id].template {
                    Some((t, args)) if *t != *id => args.clone(),
                    _ => vec![],
                };
                targs.extend(self.p.method_targs.get(&f).cloned().unwrap_or_default());
                Some(self.fn_instance(f, targs))
            }
            _ => None,
        }
    }

    fn rewrite(&mut self, fid: FnId, map: &HashMap<u32, Ty>) {
        // Rewritten in a copy rather than in place: the copy's vectors are exactly as long as
        // they need, where the checker left room in each, so the program held from here on is
        // smaller (6 MB of a 50,000-line build) for little time.
        let mut f = self.p.fns[fid].clone();
        for l in &mut f.locals {
            l.ty = self.subst(&l.ty, map);
        }
        f.ret = self.subst(&f.ret, map);
        let mut visit = |e: &mut ir::Expr| {
            e.ty = self.subst(&e.ty, map);
            match &mut e.kind {
                K::Call(callee, targs, _, _) if !targs.is_empty() => {
                    let concrete: Vec<Ty> = targs.iter().map(|t| self.subst(t, map)).collect();
                    *callee = self.fn_instance(*callee, concrete);
                    targs.clear();
                }
                K::FnRef(callee, targs) if !targs.is_empty() => {
                    let concrete: Vec<Ty> = targs.iter().map(|t| self.subst(t, map)).collect();
                    *callee = self.fn_instance(*callee, concrete);
                    targs.clear();
                }
                K::Closure(c) if !c.targs.is_empty() => {
                    let concrete: Vec<Ty> = c.targs.iter().map(|t| self.subst(t, map)).collect();
                    c.fid = self.fn_instance(c.fid, concrete);
                    c.targs.clear();
                }
                K::IfaceCall(name, args, order) => {
                    let recv = args[0].expr.ty.clone();
                    let name = name.clone();
                    let target = self.method_of(&recv, &name).expect("bounds were checked");
                    let args = std::mem::take(args);
                    let order = std::mem::take(order);
                    e.kind = K::Call(target, vec![], args, order);
                }
                K::Coerce(Coerce::ToAny(i), x) => {
                    let i = *i;
                    if let Ty::Boxed(inner) = &x.ty {
                        let t = (**inner).clone();
                        if !self.vtables.contains_key(&(t.clone(), i)) {
                            let names: Vec<String> = self.p.interfaces[i].methods.iter().map(|m| m.name.clone()).collect();
                            let fs = names.iter().map(|n| self.method_of(&t, n).expect("implements was checked")).collect();
                            self.vtables.insert((t, i), fs);
                        }
                    }
                }
                K::Match(m) => m.ty = self.subst(&m.ty, map),
                // `Wrap<T>.Failed(...)` in generic code names the enum's abstract instance; its
                // type, substituted above, is the concrete one.
                K::Variant(eid, _, _, _) => {
                    if let Ty::Enum(id) = e.ty {
                        *eid = id;
                    }
                }
                _ => {}
            }
        };
        ir::walk_block_mut(&mut f.body, &mut visit);
        self.p.fns[fid] = f;
    }
}
