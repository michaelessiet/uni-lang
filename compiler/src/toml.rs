//! The part of TOML that `uni.toml` and `uni.lock` use: `[table]`, `[[array of tables]]`,
//! `key = value` with strings, integers, booleans, arrays `["a", "b"]` (which may go on over
//! several lines) and inline tables `{ k = "v" }`, and `#` comments.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Array(Vec<Value>),
    Table(BTreeMap<String, Value>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Doc {
    /// `[name]` tables; the keys before any header are in the table named "".
    pub tables: BTreeMap<String, BTreeMap<String, Value>>,
    /// `[[name]]` arrays of tables.
    pub arrays: BTreeMap<String, Vec<BTreeMap<String, Value>>>,
}

impl Doc {
    pub fn table(&self, name: &str) -> Option<&BTreeMap<String, Value>> {
        self.tables.get(name)
    }
}

/// Parses a document; errors give the 1-based line.
pub fn parse(text: &str) -> Result<Doc, String> {
    let mut doc = Doc::default();
    doc.tables.insert(String::new(), BTreeMap::new());
    enum Cur {
        Table(String),
        Array(String),
    }
    let mut cur = Cur::Table(String::new());
    let lines: Vec<&str> = text.lines().collect();
    let mut at = 0;
    while at < lines.len() {
        let n = at;
        let mut line = strip_comment(lines[at]).trim().to_string();
        at += 1;
        // An array that is not closed on its line goes on over the next ones.
        while open_brackets(&line) > 0 && at < lines.len() {
            line.push(' ');
            line.push_str(strip_comment(lines[at]).trim());
            at += 1;
        }
        if line.is_empty() {
            continue;
        }
        let err = |m: &str| format!("line {}: {}", n + 1, m);
        if let Some(name) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
            let name = name.trim().to_string();
            doc.arrays.entry(name.clone()).or_default().push(BTreeMap::new());
            cur = Cur::Array(name);
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = name.trim().to_string();
            if doc.tables.contains_key(&name) && !name.is_empty() {
                return Err(err(&format!("table `[{}]` appears twice", name)));
            }
            doc.tables.insert(name.clone(), BTreeMap::new());
            cur = Cur::Table(name);
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { return Err(err("expected `key = value`")) };
        let key = unquote_key(k.trim());
        let (value, rest) = parse_value(v.trim()).map_err(|m| err(&m))?;
        if !rest.trim().is_empty() {
            return Err(err("unexpected text after the value"));
        }
        let table = match &cur {
            Cur::Table(t) => doc.tables.get_mut(t).unwrap(),
            Cur::Array(a) => doc.arrays.get_mut(a).unwrap().last_mut().unwrap(),
        };
        if table.insert(key.clone(), value).is_some() {
            return Err(err(&format!("`{}` is set twice", key)));
        }
    }
    Ok(doc)
}

/// How many `[` outside strings the value of a `key = value` line leaves open: more than none
/// means the value goes on over the next line.
fn open_brackets(line: &str) -> i32 {
    let Some((_, value)) = line.split_once('=') else { return 0 };
    let (mut depth, mut in_str, mut escaped) = (0, false, false);
    for c in value.chars() {
        match c {
            '\\' if in_str => {
                escaped = !escaped;
                continue;
            }
            '"' if !escaped => in_str = !in_str,
            '[' if !in_str => depth += 1,
            ']' if !in_str => depth -= 1,
            _ => {}
        }
        escaped = false;
    }
    depth
}

fn unquote_key(k: &str) -> String {
    k.strip_prefix('"').and_then(|k| k.strip_suffix('"')).unwrap_or(k).to_string()
}

/// A line without its comment; `#` inside a string is kept.
fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            '\\' if in_str => escaped = !escaped,
            '"' if !escaped => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    line
}

fn parse_value(s: &str) -> Result<(Value, &str), String> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Ok((Value::Str(out), &rest[i + 1..])),
                '\\' => match chars.next() {
                    Some((_, 'n')) => out.push('\n'),
                    Some((_, 't')) => out.push('\t'),
                    Some((_, c)) => out.push(c),
                    None => break,
                },
                c => out.push(c),
            }
        }
        return Err("unterminated string".into());
    }
    if let Some(mut rest) = s.strip_prefix('[') {
        let mut items = vec![];
        loop {
            rest = rest.trim_start();
            if let Some(r) = rest.strip_prefix(']') {
                return Ok((Value::Array(items), r));
            }
            if rest.is_empty() {
                return Err("an array needs a closing `]`".into());
            }
            let (v, r) = parse_value(rest)?;
            items.push(v);
            rest = r.trim_start();
            if let Some(r) = rest.strip_prefix(',') {
                rest = r;
            } else if !rest.starts_with(']') {
                return Err("expected `,` or `]` in an array".into());
            }
        }
    }
    if let Some(mut rest) = s.strip_prefix('{') {
        let mut t = BTreeMap::new();
        loop {
            rest = rest.trim_start();
            if let Some(r) = rest.strip_prefix('}') {
                return Ok((Value::Table(t), r));
            }
            let Some((k, r)) = rest.split_once('=') else { return Err("expected `key = value` in `{ }`".into()) };
            let (v, r) = parse_value(r)?;
            t.insert(unquote_key(k.trim()), v);
            rest = r.trim_start();
            if let Some(r) = rest.strip_prefix(',') {
                rest = r;
            } else if !rest.starts_with('}') {
                return Err("expected `,` or `}`".into());
            }
        }
    }
    let end = s.find(|c: char| c == ',' || c == '}' || c == ']' || c.is_whitespace()).unwrap_or(s.len());
    let word = &s[..end];
    let v = match word {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        w => match w.replace('_', "").parse::<i64>() {
            Ok(n) => Value::Int(n),
            Err(_) => return Err(format!("`{}` is not a value; strings are written in quotes", w)),
        },
    };
    Ok((v, &s[end..]))
}

/// `"text"` with quotes and backslashes escaped.
pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &Value) -> Vec<String> {
        match v {
            Value::Array(items) => items.iter().map(|i| i.as_str().unwrap().to_string()).collect(),
            other => panic!("not an array: {:?}", other),
        }
    }

    #[test]
    fn arrays() {
        let doc = parse("[native]\nsources = [\"a.c\", \"b, ]c.cc\"]\nempty = []\ninclude = [\n    \"inc\", # a comment\n    \"vendor/include\",\n]\nnums = [1, 2]\n[native.target.macos]\nframeworks = [\"Metal\"]\n").unwrap();
        let t = doc.table("native").unwrap();
        assert_eq!(strings(&t["sources"]), ["a.c", "b, ]c.cc"]);
        assert_eq!(strings(&t["empty"]), Vec::<String>::new());
        assert_eq!(strings(&t["include"]), ["inc", "vendor/include"]);
        assert_eq!(t["nums"], Value::Array(vec![Value::Int(1), Value::Int(2)]));
        assert_eq!(strings(&doc.table("native.target.macos").unwrap()["frameworks"]), ["Metal"]);
        assert!(parse("x = [\"a\"\n").unwrap_err().contains("line 1"));
        assert!(parse("x = [\"a\" \"b\"]\n").is_err());
    }
}
