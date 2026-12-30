//! A project's own file: `schemify.lua`, a Lua table, or `schemify.project`, the records it was
//! before. Every command reads and writes it here as records, and does not see which it is; where
//! both are there the Lua file is the project's, as in Schemify.
//!
//! The Lua file is read as the plain table it is written as (`return { libs = {...}, set = {...} }`):
//! strings, numbers, booleans and tables, nothing computed. [`write`] changes only the rows of
//! `libs` and `set` that differ, in the text, so comments and everything else stay; the result is
//! read back before it is written.

use std::io::{Error, ErrorKind, Result};
use std::path::Path;

use schemify_format::{Document, FileKind, RecordKind, parse, write as records_text};

/// The records' name, by which the converters ask for the project's file.
pub(super) const OLD: &str = "schemify.project";
const LUA: &str = "schemify.lua";
/// Tables inside tables a project's file may hold.
const DEPTH_MAX: usize = 32;

/// The project file of `dir` as records.
pub(super) fn read(dir: &Path) -> Result<Vec<u8>> {
    match std::fs::read_to_string(dir.join(LUA)) {
        Ok(text) => records(&text).map(String::into_bytes).map_err(bad),
        Err(e) if e.kind() == ErrorKind::NotFound => std::fs::read(dir.join(OLD)),
        Err(e) => Err(e),
    }
}

/// Makes `want` (records) the content of the project file of `dir`.
pub(super) fn write(dir: &Path, want: &[u8]) -> Result<()> {
    let path = dir.join(LUA);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let next = change(&text, want).map_err(bad)?;
            if next != text {
                let tmp = dir.join("schemify.lua.tmp");
                std::fs::write(&tmp, next)?;
                std::fs::rename(&tmp, &path)?;
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => std::fs::write(dir.join(OLD), want),
        Err(e) => Err(e),
    }
}

fn bad(why: String) -> Error {
    Error::new(ErrorKind::InvalidData, why)
}

/// A value of the table, with where it stands in the text (the braces of a table included).
struct Node {
    at: std::ops::Range<usize>,
    value: Value,
}

enum Value {
    /// A string, a number or a boolean, as the text it stands for.
    Text(String),
    Table(Vec<Item>),
}

/// One item of a table; `at` is all of it, from its key to its value.
struct Item {
    key: Option<String>,
    at: std::ops::Range<usize>,
    node: Node,
}

impl Node {
    fn items(&self) -> &[Item] {
        match &self.value {
            Value::Table(items) => items,
            Value::Text(_) => &[],
        }
    }

    fn get(&self, key: &str) -> Option<&Node> {
        let found = |i: &&Item| i.key.as_deref() == Some(key);
        self.items().iter().rfind(found).map(|i| &i.node)
    }

    fn text(&self, key: &str) -> Option<&str> {
        match &self.get(key)?.value {
            Value::Text(t) => Some(t),
            Value::Table(_) => None,
        }
    }
}

struct Lua<'a> {
    text: &'a str,
    at: usize,
}

/// The table `text` returns.
fn table(text: &str) -> std::result::Result<Node, String> {
    let mut l = Lua { text, at: 0 };
    l.space();
    if l.word() != "return" {
        return Err(l.why("it computes its rows: a plain `return { ... }` is expected"));
    }
    let root = l.node(0)?;
    l.space();
    if l.text[l.at..].starts_with(';') {
        l.at += 1;
        l.space();
    }
    if l.at < text.len() || !matches!(root.value, Value::Table(_)) {
        return Err(l.why("a plain `return { ... }` is expected"));
    }
    Ok(root)
}

impl Lua<'_> {
    fn why(&self, what: &str) -> String {
        let line = 1 + self.text[..self.at].matches('\n').count();
        format!("{LUA}: line {line}: {what}")
    }

    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    /// Past blanks and comments.
    fn space(&mut self) {
        loop {
            let rest = &self.text[self.at..];
            let n = rest.len() - rest.trim_start().len();
            self.at += n;
            if !self.text[self.at..].starts_with("--") {
                return;
            }
            self.at += 2;
            if self.long().is_none() {
                let rest = &self.text[self.at..];
                self.at += rest.find('\n').unwrap_or(rest.len());
            }
        }
    }

    /// A long bracket (`[[...]]`, `[==[...]==]`) that begins here, and past it.
    fn long(&mut self) -> Option<String> {
        let rest = &self.text[self.at..];
        let eq = rest.strip_prefix('[')?;
        let n = eq.len() - eq.trim_start_matches('=').len();
        let body = eq[n..].strip_prefix('[')?;
        let end = format!("]{}]", "=".repeat(n));
        let len = body.find(&end)?;
        self.at += 2 + n + len + end.len();
        Some(
            body[..len]
                .strip_prefix('\n')
                .unwrap_or(&body[..len])
                .to_owned(),
        )
    }

    fn word(&mut self) -> &str {
        let from = self.at;
        while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
            self.at += 1;
        }
        &self.text[from..self.at]
    }

    fn string(&mut self) -> std::result::Result<String, String> {
        let quote = self.peek();
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.at..].chars().next() else {
                return Err(self.why("a string that does not end"));
            };
            self.at += c.len_utf8();
            match c {
                '\n' => return Err(self.why("a string that does not end")),
                '\\' => {
                    let e = self.peek();
                    self.at += 1;
                    out.push(match e {
                        b'\\' | b'"' | b'\'' => char::from(e),
                        _ => return Err(self.why("an escape that is not read here")),
                    });
                }
                _ if u32::from(c) == u32::from(quote) => return Ok(out),
                _ => out.push(c),
            }
        }
    }

    /// The value that begins here, `depth` tables deep.
    fn node(&mut self, depth: usize) -> std::result::Result<Node, String> {
        self.space();
        let from = self.at;
        let value = match self.peek() {
            b'"' | b'\'' => Value::Text(self.string()?),
            b'[' => match self.long() {
                Some(t) => Value::Text(t),
                None => return Err(self.why("a value is expected")),
            },
            b'{' if depth < DEPTH_MAX => Value::Table(self.items(depth)?),
            b'-' | b'.' | b'0'..=b'9' => {
                let number = |c: u8| c.is_ascii_alphanumeric() || b"+-.".contains(&c);
                while number(self.peek()) {
                    self.at += 1;
                }
                Value::Text(self.text[from..self.at].to_owned())
            }
            _ => match self.word() {
                w @ ("true" | "false") => Value::Text(w.to_owned()),
                _ => {
                    self.at = from;
                    return Err(self.why("it computes a value: only plain ones are read here"));
                }
            },
        };
        if matches!(&value, Value::Text(t) if t.contains(char::is_control)) {
            self.at = from;
            return Err(self.why("a text of one line is expected"));
        }
        let at = from..self.at;
        self.space();
        if matches!(self.peek(), b',' | b';' | b'}' | 0) {
            Ok(Node { at, value })
        } else {
            Err(self.why("it computes a value: only plain ones are read here"))
        }
    }

    fn items(&mut self, depth: usize) -> std::result::Result<Vec<Item>, String> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            self.space();
            if self.peek() == b'}' {
                self.at += 1;
                return Ok(out);
            }
            let from = self.at;
            let key = self.key()?;
            let node = self.node(depth + 1)?;
            let at = from..node.at.end;
            out.push(Item { key, at, node });
            match self.peek() {
                b',' | b';' => self.at += 1,
                b'}' => {}
                _ => return Err(self.why("a table that does not end")),
            }
        }
    }

    /// The key that begins here (`name =`, `["name"] =`), and past its `=`; none for a list's item.
    fn key(&mut self) -> std::result::Result<Option<String>, String> {
        let from = self.at;
        let name = if self.peek() == b'[' && !self.text[from..].starts_with("[[") {
            self.at += 1;
            let Node {
                value: Value::Text(t),
                ..
            } = self.bracketed()?
            else {
                return Err(self.why("a name is expected"));
            };
            t
        } else {
            self.word().to_owned()
        };
        self.space();
        let rest = &self.text[self.at..];
        if name.is_empty() || !rest.starts_with('=') || rest.starts_with("==") {
            self.at = from;
            return Ok(None);
        }
        self.at += 1;
        Ok(Some(name))
    }

    fn bracketed(&mut self) -> std::result::Result<Node, String> {
        self.space();
        let from = self.at;
        if !matches!(self.peek(), b'"' | b'\'') {
            return Err(self.why("a name in quotes is expected"));
        }
        let value = Value::Text(self.string()?);
        let at = from..self.at;
        self.space();
        if self.peek() != b']' {
            return Err(self.why("a `]` is expected"));
        }
        self.at += 1;
        Ok(Node { at, value })
    }
}

/// The records of the project file `text`: its libraries and its `set` rows.
fn records(text: &str) -> std::result::Result<String, String> {
    let root = table(text)?;
    let mut d = Document::new(FileKind::Project);
    for i in root.get("libs").map_or(&[][..], Node::items) {
        let lib = &i.node;
        let Some(name) = lib.text("name") else {
            return Err(format!("{LUA}: a library without a name"));
        };
        let from = ["path", "map", "git", "url"];
        let Some((kind, at)) = from.iter().find_map(|k| Some((*k, lib.text(k)?))) else {
            return Err(format!(
                "{LUA}: library {name}: no `path`, `git`, `url` or `map`"
            ));
        };
        d.begin_record(RecordKind::Lib);
        for f in [name, kind, at] {
            d.push_field(f);
        }
        if let Some(pin) = lib.text("rev").or(lib.text("sha256")) {
            d.push_field(pin);
        }
        if let Some(sub) = lib.text("subdir") {
            d.push_attr("subdir");
            d.push_value(sub);
        }
    }
    for i in root.get("set").map_or(&[][..], Node::items) {
        if let (Some(key), Value::Text(v)) = (&i.key, &i.node.value) {
            d.begin_record(RecordKind::Set);
            d.push_field(key);
            d.push_field(v);
        }
    }
    Ok(records_text(&d))
}

/// A row as it is compared and written: its name, and its Lua.
type Row = (String, String);

/// The library and the `set` rows of `text` (records).
fn rows(text: &[u8]) -> std::result::Result<[Vec<Row>; 2], String> {
    let d = parse(text).map_err(|e| format!("{OLD}: {e}"))?;
    let mut out = [Vec::new(), Vec::new()];
    for r in 0..d.record_count() {
        let f = |k| d.field(r, k).unwrap_or("");
        match d.record_kind(r) {
            RecordKind::Lib => {
                let mut lua = format!("{{ name = {}, {} = {}", quote(f(0)), f(1), quote(f(2)));
                if let Some(pin) = d.field(r, 3) {
                    let key = if f(1) == "git" { "rev" } else { "sha256" };
                    lua += &format!(", {key} = {}", quote(pin));
                }
                if let Some(sub) = d.find_attr(r, "subdir").and_then(|a| d.attr_value(a, 0)) {
                    lua += &format!(", subdir = {}", quote(sub));
                }
                out[0].push((f(0).to_owned(), lua + " }"));
            }
            RecordKind::Set => out[1].push((f(0).to_owned(), quote(f(1)))),
            _ => {}
        }
    }
    Ok(out)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The Lua text `old` with the rows of `want` (records) that it has not, or has otherwise. A row
/// that `want` has not stays: no command takes a library out.
fn change(old: &str, want: &[u8]) -> std::result::Result<String, String> {
    let have = rows(records(old)?.as_bytes())?;
    let want = rows(want)?;
    let mut text = old.to_owned();
    for (k, key) in ["libs", "set"].into_iter().enumerate() {
        for (name, lua) in &want[k] {
            // The last row of a name is the one that is read.
            if have[k]
                .iter()
                .rfind(|r| r.0 == *name)
                .is_some_and(|r| r.1 == *lua)
            {
                continue;
            }
            text = put(&text, key, name, lua)?;
        }
    }
    let got = rows(records(&text)?.as_bytes())?;
    for (g, w) in got.iter().zip(&want) {
        if let Some(r) = w.iter().find(|r| g.iter().rfind(|x| x.0 == r.0) != Some(r)) {
            return Err(format!("{LUA}: put this in it by hand: {}", r.1));
        }
    }
    Ok(text)
}

/// `text` with row `name` of its table `key` (`libs` or `set`) as `lua`.
fn put(text: &str, key: &str, name: &str, lua: &str) -> std::result::Result<String, String> {
    let root = table(text)?;
    let named = |i: &&Item| match key {
        "set" => i.key.as_deref() == Some(name),
        _ => i.node.text("name") == Some(name),
    };
    let row = match key {
        "set" if is_name(name) => format!("{name} = {lua}"),
        "set" => format!("[{}] = {lua}", quote(name)),
        _ => lua.to_owned(),
    };
    let mut out = text.to_owned();
    match root.get(key) {
        Some(t) => match t.items().iter().rfind(named) {
            Some(i) => out.replace_range(i.at.clone(), &row),
            None => insert(&mut out, t, &row, "    "),
        },
        None => insert(
            &mut out,
            &root,
            &format!("{key} = {{\n    {row},\n  }}"),
            "  ",
        ),
    }
    Ok(out)
}

fn is_name(s: &str) -> bool {
    !s.starts_with(|c: char| c.is_ascii_digit())
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// Adds `row` at the end of table `t` of `text`, on a line of its own indented by `indent`.
fn insert(text: &mut String, t: &Node, row: &str, indent: &str) {
    let close = t.at.end - 1;
    // Before the line of the closing brace, when nothing else is on it.
    let line = text[..close].rfind('\n').map_or(0, |n| n + 1);
    let alone = line > t.at.start && text[line..close].trim().is_empty();
    let (at, tail) = if alone {
        (line, String::new())
    } else {
        (close, indent[2..].to_owned())
    };
    text.insert_str(
        at,
        &format!("{}{indent}{row},\n{tail}", if alone { "" } else { "\n" }),
    );
    if let Some(last) = t.items().last() {
        let after = last.at.end;
        let mut l = Lua { text, at: after };
        l.space();
        if !matches!(l.peek(), b',' | b';') {
            text.insert(after, ',');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIT: &str = "---@type schemify.Project\nreturn {\n  libs = {\n    -- the cells\n    \
        { name = \"cells\", path = \".\" },\n    { name = 'asap7', path = [[kits/asap7]] }, -- kit\n    \
        { name = \"tech\", map = \"tech.map\" },\n  },\n  set = { PDK_ROOT = \"kits\" },\n}\n";

    #[test]
    fn a_lua_project_reads_as_records() {
        let want = "schemify 1 project\n\nlib cells path .\nlib asap7 path kits/asap7\n\
            lib tech map tech.map\n\nset PDK_ROOT kits\n";
        let got = records(KIT).unwrap();
        assert_eq!(rows(got.as_bytes()), rows(want.as_bytes()));
        assert_eq!(
            rows(records("return {}").unwrap().as_bytes()).unwrap()[0].len(),
            0
        );
        let libs = crate::design::manifest_libs(got.as_bytes()).unwrap();
        assert_eq!(libs["asap7"], "kits/asap7");
    }

    #[test]
    fn a_file_that_computes_is_refused_with_its_line() {
        for (text, line) in [
            ("local x = 1\nreturn { libs = {} }", 1),
            ("return {\n  libs = more(),\n}", 2),
            ("return {\n  set = { A = \"a\" .. b },\n}", 2),
            ("return {\n  set = { A = \"a", 2),
            ("return { libs = {", 1),
            ("return {} + 1", 1),
            ("return {\n  root = [[a\nb]],\n}", 2),
        ] {
            let why = records(text).unwrap_err();
            assert!(
                why.starts_with(&format!("schemify.lua: line {line}: ")),
                "{why}"
            );
        }
        let deep = format!("return {}", "{".repeat(100));
        assert!(records(&deep).is_err());
        assert!(records("return { libs = { { path = \".\" } } }").is_err());
    }

    #[test]
    fn a_library_is_added_and_the_rest_stays() {
        let mut want = records(KIT).unwrap();
        want += "lib amp path imp/amp\nset PDK_MODELS /m/all.lib\n";
        let got = change(KIT, want.as_bytes()).unwrap();
        assert!(
            got.contains("    { name = \"amp\", path = \"imp/amp\" },\n  },\n  set"),
            "{got}"
        );
        assert!(got.contains("PDK_MODELS = \"/m/all.lib\","), "{got}");
        assert!(got.contains("-- the cells") && got.contains("[[kits/asap7]] }, -- kit"));
        // The same rows again change nothing; another value replaces the row.
        assert_eq!(change(&got, want.as_bytes()).unwrap(), got);
        let moved = want.replace("imp/amp", "lib/amp");
        assert!(
            change(&got, moved.as_bytes())
                .unwrap()
                .contains("path = \"lib/amp\"")
        );
    }

    #[test]
    fn a_library_goes_into_any_layout_of_the_file() {
        let want = b"schemify 1 project\nlib amp path amp\n";
        for text in [
            "return {}",
            "return {\n}\n",
            "return { libs = {} }",
            "return { libs = { { name = \"a\", path = \"a\" } } }",
            "return {\n  libs = {\n    { name = \"a\", path = \"a\" } -- last\n  }\n}\n",
            "return { root = \"cells\" }",
        ] {
            let got = change(text, want).unwrap();
            let libs = rows(records(&got).unwrap().as_bytes()).unwrap();
            assert_eq!(libs[0].last().unwrap().0, "amp", "{got}");
        }
    }

    #[test]
    fn the_lua_file_is_the_projects_where_both_are() {
        let dir = std::env::temp_dir().join(format!("sfy-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read(&dir).unwrap_err().kind(), ErrorKind::NotFound);
        write(&dir, b"schemify 1 project\n").unwrap();
        assert_eq!(read(&dir).unwrap(), b"schemify 1 project\n");
        std::fs::write(dir.join(LUA), KIT).unwrap();
        assert!(read(&dir).unwrap().starts_with(b"schemify 1 project"));
        let mut want = read(&dir).unwrap();
        want.extend_from_slice(b"lib amp path amp\n");
        write(&dir, &want).unwrap();
        assert!(
            std::fs::read_to_string(dir.join(LUA))
                .unwrap()
                .contains("name = \"amp\"")
        );
        assert_eq!(
            std::fs::read(dir.join(OLD)).unwrap(),
            b"schemify 1 project\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A command finds a library through the Lua file, and an import puts its own there.
    #[test]
    fn commands_work_in_a_lua_project() {
        let dir = std::env::temp_dir().join(format!("sfy-lua-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("kits/dev")).unwrap();
        let lua = "return {\n  libs = { { name = \"dev\", path = \"kits/dev\" } },\n}\n";
        std::fs::write(dir.join(LUA), lua).unwrap();
        let part = "schemify 1 shprim\n  prefix X\n\npin a inout 0 0\nimpl spice spice\n";
        std::fs::write(dir.join("kits/dev/part.shprim"), part).unwrap();
        let top = "schemify 1 shcomp\n\nimpl sch schematic\n\ninst 000001 dev:part\n  at 0 0 R0\n  name X1\n";
        std::fs::write(dir.join("top.shcomp"), top).unwrap();
        let run = |args: &[&str]| {
            crate::cli::run(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
        };
        let root = dir.to_str().unwrap();
        assert_eq!(run(&["xschem-export", root, "top.shcomp", "-o", "xs"]), 0);
        assert!(dir.join("xs/dev/part.sym").is_file());
        assert_eq!(
            run(&["virtuoso-export", root, "top.shcomp", "-o", "top.sfyx"]),
            0
        );
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(LUA), "return {\n}\n").unwrap();
        std::fs::copy(dir.join("top.sfyx"), other.join("top.sfyx")).unwrap();
        assert_eq!(
            run(&["virtuoso-import", other.to_str().unwrap(), "top.sfyx"]),
            0
        );
        let got = std::fs::read_to_string(other.join(LUA)).unwrap();
        assert!(got.contains("{ name = \"dev\", path = \"dev\" },"), "{got}");
        assert!(!other.join(OLD).exists());
        // One that computes its libraries is refused, and nothing is written.
        std::fs::write(dir.join(LUA), "return { libs = libs() }").unwrap();
        assert_eq!(run(&["xschem-export", root, "top.shcomp", "-o", "no"]), 1);
        assert!(!dir.join("no").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
