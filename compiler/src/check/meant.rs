//! What a name that a built-in type does not have was meant to be: a method by its name in
//! another language, a misspelt one, one of the iterators, or one of the value inside an
//! optional. Used for the messages of E0103 and E0101.

use super::*;

/// What stands for a name of another language.
enum Ours {
    Method(&'static str),
    Say(String),
}

/// The method that another language calls `name` (in snake_case), on a type like `t`; `recv`
/// is the receiver as written.
fn known_as(t: &Ty, name: &str, recv: &str) -> Option<Ours> {
    use Ours::{Method, Say};
    let say = |s: String| Some(Say(s));
    match t {
        Ty::Str | Ty::String => match name {
            "length" | "size" | "count" => Some(Method("len")),
            "substring" | "substr" | "slice" | "sub_string" => say(format!("a part of a text is `{}[from..to]`", recv)),
            "index_of" | "position" | "index" => Some(Method("find")),
            "last_index_of" | "find_last" => Some(Method("rfind")),
            "remove_prefix" | "trim_prefix" | "without_prefix" => Some(Method("strip_prefix")),
            "remove_suffix" | "trim_suffix" | "without_suffix" => Some(Method("strip_suffix")),
            "ellipsize" | "ellipsis" | "abbreviate" => Some(Method("shorten")),
            "has_prefix" | "begins_with" => Some(Method("starts_with")),
            "has_suffix" => Some(Method("ends_with")),
            "includes" | "has" => Some(Method("contains")),
            "to_upper_case" | "to_uppercase" | "upper" | "uppercase" | "uppercased" => Some(Method("to_upper")),
            "to_lower_case" | "to_lowercase" | "lower" | "lowercase" | "lowercased" => Some(Method("to_lower")),
            "strip" | "trimmed" => Some(Method("trim")),
            "replace_all" | "replacing" => Some(Method("replace")),
            "split_lines" => Some(Method("lines")),
            "to_string" | "clone" | "to_owned" | "to_str" => Some(Method("copy")),
            "push_str" | "append" | "concat" | "add" | "push_string" if *t == Ty::String => Some(Method("push")),
            "append" | "concat" | "add" | "plus" => say("texts are put together with interpolation: `\"{a}{b}\"`".into()),
            _ => None,
        },
        Ty::List(_) | Ty::Slice(_) | Ty::Array(..) => match name {
            "length" | "size" => Some(Method("len")),
            "is_empty" | "empty" => say(format!("write `{}.len == 0`", recv)),
            "includes" | "has" => Some(Method("contains")),
            "to_vec" | "clone" | "to_list" => Some(Method("copy")),
            "sorted" => say("`sort()` puts the list itself in order; `copy()` it first to keep the old one".into()),
            "reversed" => say("`reverse()` turns the list itself around; `copy()` it first to keep the old one".into()),
            "join" => say(format!("`join` is for lists of text: `{}.iter().map((x) => \"{{x}}\").to_list().join(...)`", recv)),
            "for_each" => say(format!("write `for x in {} {{ ... }}`", recv)),
            "get" | "at" => say(format!("an item is `{}[index]`, which stops the program when there is none", recv)),
            "append" | "add" | "push_back" if matches!(t, Ty::List(_)) => Some(Method("push")),
            "push_all" | "append_all" | "add_all" | "extend_from_slice" => matches!(t, Ty::List(_)).then_some(Method("extend")),
            "pop_back" | "remove_last" if matches!(t, Ty::List(_)) => Some(Method("pop")),
            "remove_at" | "erase" | "delete" if matches!(t, Ty::List(_)) => Some(Method("remove")),
            "find_index" | "position" => say(format!("`{}.iter().position((x) => ...)` is where the first that passes is, and `index_of(value)` where a value is", recv)),
            "sort_by_key" | "sort_with" => Some(Method("sort_by")),
            _ => None,
        },
        Ty::Map(..) => match name {
            "length" | "size" | "count" => Some(Method("len")),
            "insert" | "put" | "set" | "add" => say(format!("write `{}[key] = value`", recv)),
            "has" | "has_key" | "contains_key" | "includes" => Some(Method("contains")),
            "delete" | "erase" => Some(Method("remove")),
            "items" | "iter" | "pairs" => Some(Method("entries")),
            "get_or" | "get_or_default" => say(format!("write `{}.get(key) ?? other`", recv)),
            _ => None,
        },
        Ty::Set(_) => match name {
            "length" | "size" | "count" => Some(Method("len")),
            "add" | "put" | "push" => Some(Method("insert")),
            "has" | "includes" => Some(Method("contains")),
            "delete" | "erase" => Some(Method("remove")),
            _ => None,
        },
        Ty::Iter(_) => match name {
            "collect" | "to_vec" | "to_array" => Some(Method("to_list")),
            "for_each" => say("write a `for` loop over it".into()),
            "find_index" | "index_where" => Some(Method("position")),
            "limit" => Some(Method("take")),
            "drop" => Some(Method("skip")),
            "len" | "length" | "size" => Some(Method("count")),
            _ => None,
        },
        Ty::Option(_) => match name {
            "unwrap" | "get" | "value" | "expect" => say(format!("write `{}!`, which stops the program on `None`, or `{} ?? other`", recv, recv)),
            "unwrap_or" | "or" | "get_or" | "or_else" | "unwrap_or_else" | "value_or" => say(format!("write `{} ?? other`", recv)),
            "has_value" | "is_present" => Some(Method("is_some")),
            "is_null" | "is_nil" | "is_empty" => Some(Method("is_none")),
            "map" | "and_then" => say(format!("`{}?.name` goes on with the value when there is one", recv)),
            _ => None,
        },
        Ty::Result(..) => match name {
            "unwrap" | "expect" => say(format!("write `{}?` to pass the error on, or `{} ?? other`", recv, recv)),
            "unwrap_or" | "or" | "get_or" | "or_else" | "unwrap_or_else" => say(format!("write `{} ?? other`", recv)),
            "is_err" => Some(Method("is_error")),
            "error" => Some(Method("err")),
            _ => None,
        },
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// Adds to `d`, the error for `base.name` or, with `call` the end of its arguments,
    /// `base.name(...)`, what was meant. `have` says that the label already lists what the
    /// type has.
    pub(super) fn say_meant(&self, mut d: Diagnostic, t: &Ty, base: Span, name: &ast::Ident, call: Option<(Span, usize)>, have: bool) -> Diagnostic {
        let whole = self.text(base);
        let recv = if whole.len() <= 40 && !whole.contains('\n') { whole.clone() } else { "x".to_string() };
        let snake = to_snake(&name.name);
        let members = builtin_members(t);
        let is_field = |m: &str| members.iter().any(|(n, sig)| *n == m && !sig.contains("fn "));
        let line = self.line_of(name.span);
        // `len` instead of `length`, and instead of `length()`.
        let rename = |d: Diagnostic, to: &str| {
            let (from, at, ours) = match call {
                Some((end, 0)) if is_field(to) => (format!("{}()", name.name), Span { lo: name.span.lo, hi: end.hi }, to.to_string()),
                Some(_) if is_field(to) => return d,
                None if !is_field(to) => (name.name.clone(), name.span, format!("{}()", to)),
                _ => (name.name.clone(), name.span, to.to_string()),
            };
            d.suggestion(format!("change `{}` to `{}` on line {}", from, ours, line), vec![edit(at, ours)])
        };
        if call.is_some() && is_field(&name.name) {
            d.label = format!("`{}` is a field, so it is written without `()`", name.name);
            return rename(d, &name.name);
        }
        if call.is_none() && members.iter().any(|(n, _)| *n == name.name) {
            d.message = format!("`{}` is a method, so it must be called", name.name);
            d.label = "add `()`".into();
            return d;
        }
        // Another language's name says a call or a field; ours says which it is here.
        match known_as(t, &snake, &recv) {
            Some(Ours::Method(m)) => {
                let shown = self.show(t);
                d.label = if matches!(t, Ty::Iter(_)) { format!("an iterator has `{}`", m) } else { format!("{} `{}` has `{}`", article(&shown), shown, m) };
                return rename(d, m);
            }
            Some(Ours::Say(s)) => {
                d.label = s;
                return d;
            }
            None => {}
        }
        let steps = builtin_members(&Ty::Iter(Box::new(Ty::Poison)));
        if call.is_some() && matches!(t, Ty::List(_) | Ty::Slice(_) | Ty::Array(..) | Ty::Set(_)) && steps.iter().any(|(n, _)| *n == snake) {
            d.label = format!("`{}` is a step of an iterator", snake);
            return d.suggestion(format!("write `{}.iter().{}(...)`", recv, snake), vec![edit(Span::empty_at(base.hi), ".iter()"), edit(name.span, snake)]);
        }
        // The value inside has it: `name.len` on a `String?`.
        if let Ty::Option(inner) | Ty::Result(inner, _) = t {
            if self.has_member(inner, &name.name) {
                let shown = self.show(inner);
                if matches!(t, Ty::Option(_)) {
                    d.label = format!("this may be `None`; `if const x = {} {{ ... }}` runs with the `{}` when there is one", recv, shown);
                    return d.suggestion(format!("go on only when there is a value: change `{}.{}` to `{}?.{}` on line {}", recv, name.name, recv, name.name, line), vec![edit(Span::empty_at(base.hi), "?")]);
                }
                d.label = format!("this may be an error, and then there is no `{}`", shown);
                if self.can_propagate(t) {
                    return d.suggestion(format!("pass the error to the caller: add `?` after `{}`", recv), vec![edit(Span::empty_at(base.hi), "?")]);
                }
                if let Some(other) = fallback_literal(inner) {
                    return d.suggestion(format!("use a fallback value: change `{}` to `({} ?? {})`", recv, recv, other), vec![edit(Span::empty_at(base.lo), "("), edit(Span::empty_at(base.hi), format!(" ?? {})", other))]);
                }
                return d;
            }
        }
        // Text elsewhere cannot be added to; `builtin_members` lists `str` with `String`.
        let grows = |m: &str| *t == Ty::Str && matches!(m, "push" | "push_char" | "clear");
        let offered: Vec<&str> = members.iter().map(|m| m.0).filter(|m| !m.ends_with("_unchecked") && !grows(m)).collect();
        let plain = |s: &str| s.replace('_', "").to_lowercase();
        let near = offered.iter().find(|m| plain(m) == plain(&name.name)).copied().or_else(|| {
            // Stricter than for the program's own names: `reduce` is not `remove`.
            let limit = name.name.chars().count() / 4;
            offered.iter().map(|m| (crate::diag::edit_distance(&snake, m), *m)).filter(|(n, _)| *n <= limit).min().map(|(_, m)| m)
        });
        if let Some(m) = near {
            return rename(d, m);
        }
        if !have && !offered.is_empty() {
            let shown = self.show(t);
            let listed: Vec<String> = offered.iter().map(|m| format!("`{}`", m)).collect();
            d.label = format!("{} `{}` has {}", article(&shown), shown, join_and(&listed));
        }
        d
    }

    /// Whether a value of this type has a field or a method of this name.
    fn has_member(&self, t: &Ty, name: &str) -> bool {
        match t {
            Ty::Struct(s) => self.structs[*s].methods.contains_key(name) || self.structs[*s].fields.iter().any(|f| f.name == name),
            Ty::Enum(e) => self.enums[*e].methods.contains_key(name),
            Ty::Any(i) => self.ifaces[*i].methods.iter().any(|m| m.name == name),
            Ty::Boxed(t) | Ty::Shared(t, _) => self.has_member(t, name),
            _ => builtin_members(t).iter().any(|(n, _)| *n == name),
        }
    }

    /// The arguments of a call that is already an error, so that mistakes in them are said
    /// too. A closure whose parameters have no types is left out: what they are followed from
    /// the method.
    pub(super) fn args_of_unknown(&mut self, args: &[ast::Arg]) {
        for a in args {
            if !matches!(&a.value.kind, ast::ExprKind::Closure { params, .. } if params.iter().any(|p| p.ty.is_none())) {
                self.expr(&a.value, None);
            }
        }
    }

    /// Adds to `d`, the error for a value of type `t` at `at` where a `bool` is needed, how to
    /// ask what was meant.
    pub(super) fn say_condition(&self, d: Diagnostic, t: &Ty, at: Span) -> Diagnostic {
        let text = self.text(at);
        // Only after a name, a call and the like, so that the `.` goes to all of it.
        let simple = !text.contains(|c: char| c.is_whitespace()) && !text.starts_with(['-', '!', '*', '&', '~']);
        let mut d = d;
        match t {
            Ty::Option(_) => {
                d.label = format!("a `bool` is needed here; `if const x = {} {{ ... }}` runs with the value when there is one", if simple { &text } else { "value" });
                if simple {
                    d = d.suggestion(format!("ask whether there is a value: add `.is_some()` after `{}`", text), vec![edit(Span::empty_at(at.hi), ".is_some()")]);
                }
            }
            Ty::Result(..) if simple => {
                d = d.suggestion(format!("ask whether it went well: add `.is_ok()` after `{}`", text), vec![edit(Span::empty_at(at.hi), ".is_ok()")]);
            }
            Ty::Int(_) | Ty::F32 | Ty::F64 => d.label = "a `bool` is needed here; a number is compared, as in `n != 0`".into(),
            Ty::List(_) | Ty::Slice(_) | Ty::Array(..) | Ty::Map(..) | Ty::Set(_) if simple => d.label = format!("a `bool` is needed here, as in `{}.len != 0`", text),
            Ty::Str | Ty::String if simple => d.label = format!("a `bool` is needed here, as in `!{}.is_empty()`", text),
            _ => {}
        }
        d
    }

    /// What to write for the name of a built-in type that is called like a function, as in
    /// `i64("12")`.
    pub(super) fn type_called(name: &str) -> Option<String> {
        match name {
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" => Some(format!("a number is converted with `n as {}`, and a text is read with `{}.parse(text)`", name, name)),
            "str" | "String" => Some("a value becomes text with `\"{value}\"`, and a `str` an own `String` with `.copy()`".to_string()),
            "bool" => Some("a comparison gives a `bool`, as in `n != 0`".to_string()),
            "char" => Some("a character is written `'a'`, and a number becomes one with `n as char`".to_string()),
            _ => None,
        }
    }

    /// Adds to `d`, the error for a type that does not implement interface `i`, where that is
    /// written.
    pub(super) fn say_implements(&self, d: Diagnostic, t: &Ty, i: usize) -> Diagnostic {
        let (at, listed, methods) = match t {
            Ty::Struct(s) => {
                let s = self.structs[*s].template.as_ref().map_or(*s, |(t, _)| *t);
                (self.structs[s].decl.name.span, !self.structs[s].decl.implements.is_empty(), &self.structs[s].methods)
            }
            Ty::Enum(e) => {
                let e = self.enums[*e].template.as_ref().map_or(*e, |(t, _)| *t);
                (self.enums[e].decl.name.span, !self.enums[e].decl.implements.is_empty(), &self.enums[e].methods)
            }
            _ => return d,
        };
        let iface = &self.ifaces[i];
        let missing: Vec<String> = iface.methods.iter().filter(|m| !methods.contains_key(&m.name)).map(|m| format!("`{}`", m.name)).collect();
        // Up to the brace: `struct Pair<T> implements A {`.
        let rest = &self.src.text[at.lo as usize..];
        let Some(brace) = rest.find('{') else { return d };
        let head = rest[..brace].trim_end();
        let end = at.lo + head.len() as u32;
        let what = if listed { format!(", {}", iface.name) } else { format!(" implements {}", iface.name) };
        if !missing.is_empty() || self.src.path_of(at.lo).starts_with('<') || self.module_at(at) != self.module_at(iface.span) {
            let more = if missing.is_empty() { String::new() } else { format!(", and it would need {}", join_and(&missing)) };
            return d.related(at, format!("`implements {}` goes after the name here{}", iface.name, more));
        }
        d.suggestion(format!("write `{} {}{}` on line {}", if matches!(t, Ty::Enum(_)) { "enum" } else { "struct" }, head, what, self.line_of(at)), vec![edit(Span::empty_at(end), what)])
    }
}
