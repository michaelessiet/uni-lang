//! Exhaustiveness of `match`: finds a value no arm handles, if there is one.

use std::collections::HashMap;

use crate::ir::Pat;
use crate::types::Ty;

pub struct TypeInfo {
    /// Field types of every variant of every enum.
    pub enum_variants: Vec<Vec<Vec<Ty>>>,
    pub enum_names: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
pub enum Witness {
    Wild,
    Variant(usize, usize, Vec<Witness>),
    Some(Box<Witness>),
    None,
    Ok(Box<Witness>),
    Err(Box<Witness>),
    Bool(bool),
    Tuple(Vec<Witness>),
}

impl Witness {
    pub fn render(&self, info: &TypeInfo) -> String {
        match self {
            Witness::Wild => "_".into(),
            Witness::Variant(e, v, args) => {
                let name = info.enum_names[*e][*v].clone();
                if args.is_empty() {
                    name
                } else {
                    format!("{}({})", name, args.iter().map(|a| a.render(info)).collect::<Vec<_>>().join(", "))
                }
            }
            Witness::Some(w) => format!("Some({})", w.render(info)),
            Witness::None => "None".into(),
            Witness::Ok(w) => format!("Ok({})", w.render(info)),
            Witness::Err(w) => format!("Err({})", w.render(info)),
            Witness::Bool(b) => b.to_string(),
            Witness::Tuple(items) => format!("({})", items.iter().map(|a| a.render(info)).collect::<Vec<_>>().join(", ")),
        }
    }

    /// The first enum variant mentioned, for pointing at its declaration.
    pub fn first_variant(&self) -> Option<(usize, usize)> {
        match self {
            Witness::Variant(e, v, _) => Some((*e, *v)),
            Witness::Some(w) | Witness::Ok(w) | Witness::Err(w) => w.first_variant(),
            Witness::Tuple(items) => items.iter().find_map(|w| w.first_variant()),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Ctor {
    Variant(usize, usize),
    Some,
    None,
    Ok,
    Err,
    Bool(bool),
    Tuple(usize),
    /// A literal of a type with too many values to list.
    Lit,
}

fn all_ctors(t: &Ty, info: &TypeInfo) -> Option<Vec<Ctor>> {
    match t {
        Ty::Enum(e) => Some((0..info.enum_variants[*e].len()).map(|v| Ctor::Variant(*e, v)).collect()),
        Ty::Option(_) => Some(vec![Ctor::Some, Ctor::None]),
        Ty::Result(_, _) => Some(vec![Ctor::Ok, Ctor::Err]),
        Ty::Bool => Some(vec![Ctor::Bool(true), Ctor::Bool(false)]),
        Ty::Tuple(ts) => Some(vec![Ctor::Tuple(ts.len())]),
        _ => None,
    }
}

fn sub_types(c: &Ctor, t: &Ty, info: &TypeInfo) -> Vec<Ty> {
    match (c, t) {
        (Ctor::Variant(e, v), _) => info.enum_variants[*e][*v].clone(),
        (Ctor::Some, Ty::Option(inner)) => vec![(**inner).clone()],
        (Ctor::Ok, Ty::Result(v, _)) => vec![(**v).clone()],
        (Ctor::Err, Ty::Result(_, e)) => vec![(**e).clone()],
        (Ctor::Tuple(_), Ty::Tuple(ts)) => ts.clone(),
        _ => vec![],
    }
}

fn head(p: &Pat) -> Option<Ctor> {
    match p {
        Pat::Wild | Pat::Bind(_) => None,
        Pat::Variant { enum_id, index, .. } => Some(Ctor::Variant(*enum_id, *index)),
        Pat::Some(_) => Some(Ctor::Some),
        Pat::None => Some(Ctor::None),
        Pat::Ok(_) => Some(Ctor::Ok),
        Pat::Err(_) => Some(Ctor::Err),
        Pat::Bool(b) => Some(Ctor::Bool(*b)),
        Pat::Tuple(items) => Some(Ctor::Tuple(items.len())),
        Pat::Int(_) | Pat::Char(_) | Pat::Str(_) => Some(Ctor::Lit),
        Pat::Deref(p) => head(p),
    }
}

fn specialize(row: &[Pat], c: &Ctor, n: usize) -> Option<Vec<Pat>> {
    let first = &row[0];
    let first = match first {
        Pat::Deref(p) => &**p,
        _ => first,
    };
    let mut out: Vec<Pat> = match first {
        Pat::Wild | Pat::Bind(_) => vec![Pat::Wild; n],
        _ => {
            if head(first).as_ref() != Some(c) {
                return None;
            }
            match first {
                Pat::Variant { args, .. } => args.clone(),
                Pat::Some(p) | Pat::Ok(p) | Pat::Err(p) => vec![(**p).clone()],
                Pat::Tuple(items) => items.clone(),
                _ => vec![],
            }
        }
    };
    out.extend_from_slice(&row[1..]);
    Some(out)
}

fn build(c: &Ctor, args: Vec<Witness>) -> Witness {
    let mut args = args.into_iter();
    match c {
        Ctor::Variant(e, v) => Witness::Variant(*e, *v, args.collect()),
        Ctor::Some => Witness::Some(Box::new(args.next().unwrap_or(Witness::Wild))),
        Ctor::None => Witness::None,
        Ctor::Ok => Witness::Ok(Box::new(args.next().unwrap_or(Witness::Wild))),
        Ctor::Err => Witness::Err(Box::new(args.next().unwrap_or(Witness::Wild))),
        Ctor::Bool(b) => Witness::Bool(*b),
        Ctor::Tuple(_) => Witness::Tuple(args.collect()),
        Ctor::Lit => Witness::Wild,
    }
}

fn useful(rows: &[Vec<Pat>], tys: &[Ty], info: &TypeInfo) -> Option<Vec<Witness>> {
    if tys.is_empty() {
        return if rows.is_empty() { Some(vec![]) } else { None };
    }
    let t = &tys[0];
    // A box is matched by what it holds: patterns inside it look through it.
    if let Ty::Boxed(inner) = t {
        if !matches!(**inner, Ty::Any(_)) {
            let rows: Vec<Vec<Pat>> = rows
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    if let Pat::Deref(p) = &r[0] {
                        r[0] = (**p).clone();
                    }
                    r
                })
                .collect();
            let mut ts = tys.to_vec();
            ts[0] = (**inner).clone();
            return useful(&rows, &ts, info);
        }
    }
    // The rows by the constructor they start with, and those that start with a wildcard, so
    // that each constructor of a large enum looks only at its own rows.
    let mut by_head: HashMap<Ctor, Vec<usize>> = HashMap::new();
    let mut wild: Vec<usize> = vec![];
    for (i, r) in rows.iter().enumerate() {
        match head(&r[0]) {
            Some(c) => by_head.entry(c).or_default().push(i),
            None => wild.push(i),
        }
    }
    let default = || -> Vec<Vec<Pat>> { wild.iter().map(|&i| rows[i][1..].to_vec()).collect() };
    match all_ctors(t, info) {
        Some(all) => {
            let complete = all.iter().all(|c| by_head.contains_key(c));
            if complete {
                for c in &all {
                    let sub = sub_types(c, t, info);
                    let n = sub.len();
                    // The rows of `c` and the wildcard rows, in their order.
                    let mut which: Vec<usize> = by_head.get(c).map(|v| v.clone()).unwrap_or_default();
                    which.extend_from_slice(&wild);
                    which.sort_unstable();
                    let spec: Vec<Vec<Pat>> = which.iter().filter_map(|&i| specialize(&rows[i], c, n)).collect();
                    let mut ts = sub;
                    ts.extend_from_slice(&tys[1..]);
                    if let Some(w) = useful(&spec, &ts, info) {
                        let rest = w[n..].to_vec();
                        let mut out = vec![build(c, w[..n].to_vec())];
                        out.extend(rest);
                        return Some(out);
                    }
                }
                None
            } else {
                let w = useful(&default(), &tys[1..], info)?;
                let missing = all.iter().find(|c| !by_head.contains_key(c)).unwrap();
                let n = sub_types(missing, t, info).len();
                let mut out = vec![build(missing, vec![Witness::Wild; n])];
                out.extend(w);
                Some(out)
            }
        }
        None => {
            let w = useful(&default(), &tys[1..], info)?;
            let mut out = vec![Witness::Wild];
            out.extend(w);
            Some(out)
        }
    }
}

/// Returns a value that none of `pats` matches, or None if the patterns cover every value.
pub fn missing(pats: &[Pat], t: &Ty, info: &TypeInfo) -> Option<Witness> {
    let rows: Vec<Vec<Pat>> = pats.iter().map(|p| vec![p.clone()]).collect();
    useful(&rows, &[t.clone()], info).map(|mut w| w.remove(0))
}

/// Every case the patterns miss, at most `limit` of them: each one found is added as a
/// pattern and the search repeated.
pub fn all_missing(pats: &[Pat], t: &Ty, info: &TypeInfo, limit: usize) -> Vec<Witness> {
    let mut rows: Vec<Pat> = pats.to_vec();
    let mut out = vec![];
    while out.len() < limit {
        let Some(w) = missing(&rows, t, info) else { break };
        rows.push(as_pat(&w));
        out.push(w);
    }
    out
}

fn as_pat(w: &Witness) -> Pat {
    match w {
        Witness::Wild => Pat::Wild,
        Witness::Variant(e, v, args) => Pat::Variant { enum_id: *e, index: *v, args: args.iter().map(as_pat).collect() },
        Witness::Some(w) => Pat::Some(Box::new(as_pat(w))),
        Witness::None => Pat::None,
        Witness::Ok(w) => Pat::Ok(Box::new(as_pat(w))),
        Witness::Err(w) => Pat::Err(Box::new(as_pat(w))),
        Witness::Bool(b) => Pat::Bool(*b),
        Witness::Tuple(items) => Pat::Tuple(items.iter().map(as_pat).collect()),
    }
}
