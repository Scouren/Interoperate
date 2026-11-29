//! `schemify-interop plugin`: this program as a Schemify process plugin. Schemify starts it
//! once per project and talks to it over stdio, one JSON object per line (its
//! `docs/plugins/process-plugins.md`):
//!
//! ```text
//! host    {"abi":1,"root":"/abs/project","op_dir":"/abs/project/.schemify/plugins/interop"}
//! plugin  {"abi":1,"prefix":"interop","functions":[],"tools":[...]}
//! host    {"id":8,"tool":"interop.virtuoso_export","args":{...}}
//! plugin  {"id":8,"progress":"..."}  ...  {"id":8,"result":{...}}  or  {"id":8,"err":{"msg":"..."}}
//! ```
//!
//! Every tool is one of this command line's subcommands, run as a child of this program
//! (`current_exe`) in the project directory: the conversion logic stays in one place, a failing
//! one cannot take the plugin down, and a long one (`ciel`) streams its stderr as progress.
//! Relative paths in `args` are the project's. Tools run on threads, so one long `pdk.fetch`
//! never holds up an export.
//!
//! | Tool | Subcommand | `args` |
//! |---|---|---|
//! | `interop.virtuoso_export` | `virtuoso-export` | `bench`, `out`, `core_cells?` (true or 1), `libs?` |
//! | `interop.virtuoso_import` | `virtuoso-import` | `sfyx`, `analoglib?`, `libs?` |
//! | `interop.xschem_export` | `xschem-export` | `cells`, `out` |
//! | `interop.xschem_import` | `xschem-import` | `libs`, `out`, `roots?`, `models?`, `xschemrc?`, `no_core?` |
//! | `pdk.fetch` | `ciel` | `action` (`enable`, `fetch`, `ls-remote`), `family`, `root?`, `version?`, `libs?` |
//! | `pdk.remote_models` | `pdk-remote-models` | `host`, `family?`, `to?`, `out?` |

use std::io::{BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::plugin_json::{Json, parse, quote};

/// The protocol version this side speaks.
const ABI: u64 = 1;
/// The prefix of the manifest; `pdk.*` tools are named by what they provide, not by it.
const PREFIX: &str = "interop";
/// Every tool, as declared in the handshake.
const TOOLS: [&str; 6] = [
    "interop.virtuoso_export",
    "interop.virtuoso_import",
    "interop.xschem_export",
    "interop.xschem_import",
    "pdk.fetch",
    "pdk.remote_models",
];
/// The longest answer text, bytes (the host's lines are at most 64 KiB); the tail is kept.
const TEXT_MAX: usize = 24 * 1024;
/// Progress lines come at most this often; the host shows the latest.
const PROGRESS_GAP: Duration = Duration::from_millis(100);

/// What one tool run answers with.
type Outcome = Result<String, String>;

/// Runs the plugin until the host closes stdin; the exit status.
pub(super) fn run() -> u8 {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let hello = lines
        .next()
        .and_then(Result::ok)
        .and_then(|l| parse(&l))
        .and_then(|h| h.str("root").map(PathBuf::from));
    let Some(root) = hello else {
        eprintln!("schemify-interop plugin: expects the host's hello line on stdin (see its docs)");
        return 2;
    };
    let out = Mutex::new(std::io::stdout());
    let tools: Vec<String> = TOOLS.iter().map(|t| quote(t)).collect();
    send(
        &out,
        &format!(
            "{{\"abi\":{ABI},\"prefix\":{},\"functions\":[],\"tools\":[{}]}}",
            quote(PREFIX),
            tools.join(",")
        ),
    );
    std::thread::scope(|s| {
        for line in lines.map_while(Result::ok) {
            let Some(req) = parse(&line) else { continue };
            let (Some(id), Some(tool)) = (req.uint("id"), req.str("tool")) else {
                continue;
            };
            let (out, root) = (&out, &root);
            let (tool, args) = (
                tool.to_owned(),
                req.get("args").cloned().unwrap_or(Json::Null),
            );
            s.spawn(move || {
                let progress = |text: &str| {
                    send(
                        out,
                        &format!("{{\"id\":{id},\"progress\":{}}}", quote(text)),
                    );
                };
                let reply = match tool_run(root, &tool, &args, &progress) {
                    Ok(result) => format!("{{\"id\":{id},\"result\":{result}}}"),
                    Err(msg) => format!("{{\"id\":{id},\"err\":{{\"msg\":{}}}}}", quote(&msg)),
                };
                send(out, &reply);
            });
        }
    });
    0
}

/// One line on stdout, whole (the lock is held for the write and the flush).
fn send(out: &Mutex<std::io::Stdout>, line: &str) {
    let mut o = out
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // The host has gone when this fails; the next read of stdin ends the plugin.
    let _ = writeln!(o, "{line}").and_then(|()| o.flush());
}

/// Runs `tool` with `args` in the project `root`: the result's JSON object, or why not.
fn tool_run(root: &Path, tool: &str, args: &Json, progress: &dyn Fn(&str)) -> Outcome {
    let plan = plan(root, tool, args)?;
    let (code, stdout, stderr) = spawn_self(root, &plan.argv, progress)?;
    // Exit 1 is a refusal (problems on stderr), except `pdk-remote-models`: written, with notes.
    let notes = code == 1 && tool == "pdk.remote_models";
    if code != 0 && !notes {
        let why = tail(&stderr, 12);
        let why = if why.is_empty() {
            tail(&stdout, 12)
        } else {
            why
        };
        return Err(format!("{} exit {code}: {why}", plan.argv[0]));
    }
    let files: Vec<String> = plan
        .files
        .iter()
        .filter(|f| root.join(f).exists())
        .map(|f| quote(f))
        .collect();
    Ok(format!(
        "{{\"output\":{},\"files\":[{}]{}}}",
        quote(&clip(&stdout)),
        files.join(","),
        if notes { ",\"notes\":true" } else { "" }
    ))
}

/// The subcommand a tool runs, and the project files it writes.
struct Plan {
    argv: Vec<String>,
    files: Vec<String>,
}

fn plan(root: &Path, tool: &str, a: &Json) -> Result<Plan, String> {
    let need = |k: &str| {
        a.str(k)
            .ok_or(format!("{tool}: `{k}` (a string) is required"))
    };
    // A path the tool writes under: the project's own, never absolute or with `..`.
    let into = |k: &str| {
        let p = need(k)?;
        let escapes = Path::new(p).components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        });
        if escapes {
            return Err(format!("{tool}: `{k}` must stay inside the project: {p}"));
        }
        Ok(p)
    };
    let list = |k: &str| match a.get(k) {
        None | Some(Json::Null) => Ok(Vec::new()),
        _ => a
            .strs(k)
            .ok_or(format!("{tool}: `{k}` must be a list of strings")),
    };
    let abs = |p: &str| slash_path(&root.join(p));
    let root_s = slash_path(root);
    let mut argv: Vec<String> = Vec::new();
    let mut push = |v: &[&str]| argv.extend(v.iter().map(|s| (*s).to_owned()));
    let mut files = Vec::new();
    match tool {
        "interop.virtuoso_export" => {
            let (out, bench) = (into("out")?, need("bench")?);
            push(&["virtuoso-export", &root_s, &cell(root, bench), "-o", out]);
            if a.flag("core_cells") {
                push(&["--core-cells"]);
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
            let base = out.strip_suffix(".sfyx").unwrap_or(out);
            files = vec![
                out.to_owned(),
                format!("{base}.report.md"),
                format!("{base}.report.txt"),
            ];
        }
        "interop.virtuoso_import" => {
            let sfyx = need("sfyx")?;
            push(&["virtuoso-import", &root_s, sfyx]);
            if a.flag("analoglib") {
                push(&["--analoglib"]);
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
            files = vec![format!(
                "{}.report.md",
                sfyx.strip_suffix(".sfyx").unwrap_or(sfyx)
            )];
        }
        "interop.xschem_export" => {
            let out = into("out")?;
            push(&["xschem-export", &root_s]);
            for c in list("cells")? {
                push(&[&cell(root, c)]);
            }
            push(&["-o", out]);
        }
        "interop.xschem_import" => {
            let out = into("out")?;
            push(&["xschem-import"]);
            for l in list("libs")? {
                push(&[&abs(l)]);
            }
            for (key, flag) in [
                ("roots", "--root"),
                ("models", "--models"),
                ("xschemrc", "--xschemrc"),
            ] {
                for v in list(key)? {
                    push(&[flag, &abs(v)]);
                }
            }
            if a.flag("no_core") {
                push(&["--no-core"]);
            }
            push(&["-o", &abs(out)]);
            files = vec![format!("{}/import-report.md", out.trim_end_matches('/'))];
        }
        "pdk.fetch" => {
            let action = a.str("action").unwrap_or("enable");
            if !["enable", "fetch", "ls-remote"].contains(&action) {
                return Err(format!(
                    "pdk.fetch: action `{action}` is not enable, fetch or ls-remote"
                ));
            }
            push(&["ciel", action, "--pdk-family", need("family")?]);
            if let Some(r) = a.str("root").map(|_| into("root")).transpose()? {
                push(&["--pdk-root", &abs(r)]);
            }
            for l in list("libs")? {
                push(&["-l", l]);
            }
            if let Some(v) = a.str("version") {
                push(&[v]);
            }
        }
        "pdk.remote_models" => {
            push(&["pdk-remote-models", &root_s, "--host", need("host")?]);
            for (key, flag) in [("family", "--family"), ("to", "--to"), ("out", "-o")] {
                if let Some(v) = a.str(key) {
                    push(&[flag, v]);
                }
            }
        }
        _ => return Err(format!("{tool}: this plugin has no such tool")),
    }
    Ok(Plan { argv, files })
}

/// `bench` as a project-relative cell file: itself, or `<bench>.shbench` when only that exists.
fn cell(root: &Path, bench: &str) -> String {
    if !root.join(bench).exists() && root.join(format!("{bench}.shbench")).exists() {
        return format!("{bench}.shbench");
    }
    bench.to_owned()
}

fn slash_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Runs this program with `argv` in `root`; each line it writes to stderr goes to `progress`
/// (at most every [`PROGRESS_GAP`]). Returns its exit code, stdout and stderr.
fn spawn_self(
    root: &Path,
    argv: &[String],
    progress: &dyn Fn(&str),
) -> Result<(i32, String, String), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let mut child = Command::new(exe)
        .args(argv)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", argv[0]))?;
    let mut so = child.stdout.take().ok_or("no stdout")?;
    let se = child.stderr.take().ok_or("no stderr")?;
    let (stdout, stderr) = std::thread::scope(|s| {
        let out = s.spawn(move || {
            let mut t = Vec::new();
            let _ = so.read_to_end(&mut t);
            String::from_utf8_lossy(&t).into_owned()
        });
        let (mut err, mut last) = (String::new(), None::<Instant>);
        // A progress bar redraws with `\r`: the last redraw of a line is the line.
        for chunk in std::io::BufReader::new(se)
            .split(b'\n')
            .map_while(Result::ok)
        {
            let line = String::from_utf8_lossy(&chunk).into_owned();
            let shown = line.rsplit('\r').find(|x| !x.is_empty()).unwrap_or("");
            if !shown.trim().is_empty() && last.is_none_or(|t| t.elapsed() >= PROGRESS_GAP) {
                progress(shown.trim());
                last = Some(Instant::now());
            }
            err.push_str(&line);
            err.push('\n');
            if err.len() > 4 * TEXT_MAX {
                err.drain(..err.len() - 2 * TEXT_MAX);
            }
        }
        (out.join().unwrap_or_default(), err)
    });
    let status = child.wait().map_err(|e| format!("{}: {e}", argv[0]))?;
    Ok((status.code().unwrap_or(-1), stdout, stderr))
}

/// The last `n` non-empty lines of `text`, joined with `; `.
fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines[lines.len().saturating_sub(n)..].join("; ")
}

/// `text` cut to its last [`TEXT_MAX`] bytes (at a character boundary).
fn clip(text: &str) -> String {
    let mut at = text.len().saturating_sub(TEXT_MAX);
    while !text.is_char_boundary(at) {
        at += 1;
    }
    text[at..].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_become_subcommands() {
        let root = Path::new("/p");
        let j = |t: &str| parse(t).unwrap();
        let p = plan(
            root,
            "interop.virtuoso_export",
            &j(r#"{"bench":"tb","out":"export/tb.sfyx","libs":["a=B"],"core_cells":true}"#),
        )
        .unwrap();
        assert_eq!(
            p.argv,
            [
                "virtuoso-export",
                "/p",
                "tb",
                "-o",
                "export/tb.sfyx",
                "--core-cells",
                "--lib",
                "a=B"
            ]
        );
        assert_eq!(p.files[1], "export/tb.report.md");
        let p = plan(
            root,
            "pdk.fetch",
            &j(r#"{"family":"sky130","root":".schemify/k","libs":["l"],"version":"v1"}"#),
        )
        .unwrap();
        assert_eq!(
            p.argv,
            [
                "ciel",
                "enable",
                "--pdk-family",
                "sky130",
                "--pdk-root",
                "/p/.schemify/k",
                "-l",
                "l",
                "v1"
            ]
        );
        for (t, a) in [
            ("interop.virtuoso_export", r#"{"bench":"tb"}"#),
            ("pdk.fetch", r#"{"family":"x","action":"rm"}"#),
            ("pdk.fetch", r#"{"family":"x","libs":[1]}"#),
            (
                "interop.virtuoso_export",
                r#"{"bench":"tb","out":"../x.sfyx"}"#,
            ),
            ("interop.xschem_export", r#"{"cells":["a"],"out":"/etc"}"#),
            ("pdk.fetch", r#"{"family":"x","root":"a/../../b"}"#),
            ("nope", "{}"),
        ] {
            assert!(plan(root, t, &j(a)).is_err(), "{t} {a}");
        }
    }

    #[test]
    fn long_text_keeps_its_tail() {
        let t = "é".repeat(TEXT_MAX);
        let c = clip(&t);
        assert!(c.len() <= TEXT_MAX && t.ends_with(&c));
        assert_eq!(tail("a\n\n b \nc", 2), "b; c");
    }
}
