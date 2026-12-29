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
//! Every answer carries `"reads"`: the kit files the command opened (PDK models, technology and
//! xschemrc files, Virtuoso dumps outside the project, an installed kit's cells), through
//! [`crate::reads`], for Schemify's kit-learn report.
//!
//! | Tool | Subcommand | `args` |
//! |---|---|---|
//! | `interop.virtuoso_export` | `virtuoso-export` | `bench`, `out`, `project?`, `core_cells?` (true or 1), `libs?` |
//! | `interop.virtuoso_import` | `virtuoso-import` | `sfyx`, `project?`, `analoglib?`, `libs?` |
//! | `interop.xschem_export` | `xschem-export` | `cells`, `out`, `project?` |
//! | `interop.xschem_import` | `xschem-import` | `libs`, `out`, `roots?`, `models?`, `xschemrc?`, `no_core?` |
//! | `interop.install_skill` | `install-skill` | `dir` |
//! | `interop.virtuoso_pull` | `virtuoso-pull` | `host`, `vlib`, `cells?`, `refs?`, `pins?`, `no_maestro?`, `analoglib?`, `libs?` |
//! | `interop.virtuoso_push` | `virtuoso-push` | `cells`, `host`, `into?`, `overwrite?`, `callbacks?`, `core_cells?`, `libs?` |
//! | `pdk.fetch` | `ciel` | `action` (`enable`, `fetch`, `ls-remote`), `family`, `root?`, `version?`, `libs?` |
//! | `pdk.models` | `pdk-models` | `root`, `entries`, `from`, `to`, `out` (exit 1: `notes`) |
//! | `pdk.scan` | `pdk-scan` | `action` (`remote_script`, `scan`), `out_file`, and for `scan`: `stdin_file`, `dialect`, `entry`, `section?`, `lib?` |
//! | `pdk.remote_models` | `pdk-remote-models` | `host`, `family?`, `to?`, `out?` |
//!
//! `project` is a project-relative directory the other paths of the call are relative to (a
//! library's own project); every path written must stay inside the project. `pdk.scan` reads and
//! writes files (kit frames and scan output are larger than a line): the answer's `status` is the
//! scan's own exit status and its output is in `out_file`.

use std::io::{BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::plugin_json::{Json, parse, quote};

/// The protocol version this side speaks.
const ABI: u64 = 1;
/// The prefix of the manifest; `pdk.*` tools are named by what they provide, not by it.
const PREFIX: &str = "interop";
/// Every tool, as declared in the handshake.
const TOOLS: [&str; 11] = [
    "interop.virtuoso_export",
    "interop.virtuoso_import",
    "interop.xschem_export",
    "interop.xschem_import",
    "interop.install_skill",
    "interop.virtuoso_pull",
    "interop.virtuoso_push",
    "pdk.fetch",
    "pdk.models",
    "pdk.scan",
    "pdk.remote_models",
];
/// The longest answer text, bytes (the host's lines are at most 64 KiB); the tail is kept.
const TEXT_MAX: usize = 24 * 1024;
/// Most kit files one answer names (the host keeps at most this many an answer).
const READS_MAX: usize = 256;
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
                let (outcome, reads) = tool_run(root, &tool, &args, &progress);
                let reads = reads_json(&reads);
                let reply = match outcome {
                    Ok(result) => format!("{{\"id\":{id},\"result\":{result},{reads}}}"),
                    Err(msg) => format!(
                        "{{\"id\":{id},\"err\":{{\"msg\":{}}},{reads}}}",
                        quote(&msg)
                    ),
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

/// Runs `tool` with `args` in the project `root`: the result's JSON object, or why not, and the
/// kit files the command opened (see [`kit_reads`]).
fn tool_run(
    root: &Path,
    tool: &str,
    args: &Json,
    progress: &dyn Fn(&str),
) -> (Outcome, Vec<String>) {
    let plan = match plan(root, tool, args) {
        Ok(p) => p,
        Err(e) => return (Err(e), Vec::new()),
    };
    let log = reads_log();
    let ran = spawn_self(root, &plan, &log, progress);
    let reads = kit_reads(root, &log);
    (finish(root, &plan, ran), reads)
}

/// The answer of a finished command.
fn finish(root: &Path, plan: &Plan, ran: Result<(i32, String, String), String>) -> Outcome {
    let (code, stdout, stderr) = ran?;
    // Exit 1 is a refusal (problems on stderr), except where it means written with notes
    // (`pdk-remote-models`, `pdk-models`); `pdk-scan` answers in its output whatever its status.
    let notes = code == 1 && plan.notes_ok;
    if code != 0 && !notes && !plan.any_status {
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
        "{{\"output\":{},\"files\":[{}],\"status\":{code}{}}}",
        quote(&clip(&stdout)),
        files.join(","),
        if notes { ",\"notes\":true" } else { "" }
    ))
}

/// The subcommand a tool runs, and the project files it writes.
#[derive(Default)]
struct Plan {
    argv: Vec<String>,
    files: Vec<String>,
    /// A file (project-relative) the child reads as its stdin, and one its stdout goes to:
    /// what is too large for a line of the protocol.
    stdin: Option<String>,
    stdout: Option<String>,
    /// Exit 1 is "written, with notes", not a failure.
    notes_ok: bool,
    /// Any exit status is an answer (the output says what went wrong).
    any_status: bool,
}

/// `p` as a path below the project root, lexically: `base/p` with `.` and `..` resolved; `None`
/// when it is absolute or leaves the root.
fn below(base: &str, p: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let joined = Path::new(base).join(p);
    for c in joined.components() {
        match c {
            Component::Normal(n) => parts.push(n.to_str()?),
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

fn plan(root: &Path, tool: &str, a: &Json) -> Result<Plan, String> {
    let need = |k: &str| {
        a.str(k)
            .ok_or(format!("{tool}: `{k}` (a string) is required"))
    };
    // The project the paths of the call are relative to (default: the root itself).
    let base = match a.str("project") {
        None => "",
        Some(p) => &below("", p).ok_or(format!(
            "{tool}: `project` must stay inside the project: {p}"
        ))?,
    };
    let base = base.to_owned();
    // A path the tool writes under: inside the project, never absolute or leaving it.
    let into = |k: &str| {
        let p = need(k)?;
        below(&base, p)
            .map(|_| p)
            .ok_or(format!("{tool}: `{k}` must stay inside the project: {p}"))
    };
    // The same for a path relative to the root itself (the child runs there).
    let from_root = |k: &str| {
        let p = need(k)?;
        below("", p)
            .map(|_| p)
            .ok_or(format!("{tool}: `{k}` must stay inside the project: {p}"))
    };
    let list = |k: &str| match a.get(k) {
        None | Some(Json::Null) => Ok(Vec::new()),
        _ => a
            .strs(k)
            .ok_or(format!("{tool}: `{k}` must be a list of strings")),
    };
    let project = if base.is_empty() {
        slash_path(root)
    } else {
        slash_path(&root.join(&base))
    };
    let mut pl = Plan::default();
    let mut push = |v: &[&str]| pl.argv.extend(v.iter().map(|s| (*s).to_owned()));
    let mut files = Vec::new();
    let (mut stdin, mut stdout) = (None, None);
    let (mut notes_ok, mut any_status) = (false, false);
    match tool {
        "interop.virtuoso_export" => {
            let (out, bench) = (into("out")?, need("bench")?);
            push(&[
                "virtuoso-export",
                &project,
                &cell(&root.join(&base), bench),
                "-o",
                out,
            ]);
            if a.flag("core_cells") {
                push(&["--core-cells"]);
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
            let stem = out.strip_suffix(".sfyx").unwrap_or(out);
            for f in [
                out.to_owned(),
                format!("{stem}.report.md"),
                format!("{stem}.report.txt"),
            ] {
                files.push(below(&base, &f).unwrap_or_default());
            }
        }
        "interop.virtuoso_import" => {
            let sfyx = need("sfyx")?;
            push(&["virtuoso-import", &project, sfyx]);
            if a.flag("analoglib") {
                push(&["--analoglib"]);
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
            let stem = sfyx.strip_suffix(".sfyx").unwrap_or(sfyx);
            files = vec![below(&base, &format!("{stem}.report.md")).unwrap_or_default()];
        }
        "interop.xschem_export" => {
            let out = into("out")?;
            push(&["xschem-export", &project]);
            for c in list("cells")? {
                push(&[&cell(&root.join(&base), c)]);
            }
            push(&["-o", out]);
        }
        "interop.xschem_import" => {
            let out = from_root("out")?;
            push(&["xschem-import"]);
            for l in list("libs")? {
                push(&[l]);
            }
            for (key, flag) in [
                ("roots", "--root"),
                ("models", "--models"),
                ("xschemrc", "--xschemrc"),
            ] {
                for v in list(key)? {
                    push(&[flag, v]);
                }
            }
            if a.flag("no_core") {
                push(&["--no-core"]);
            }
            push(&["-o", out]);
            files = vec![format!("{}/import-report.md", out.trim_end_matches('/'))];
        }
        "interop.install_skill" => {
            let dir = into("dir")?;
            push(&["install-skill", dir]);
            files = vec![
                format!("{}/schemify.il", dir.trim_end_matches('/')),
                format!("{}/sfy_probe.il", dir.trim_end_matches('/')),
            ];
        }
        "interop.virtuoso_pull" => {
            push(&[
                "virtuoso-pull",
                &project,
                "--host",
                need("host")?,
                "--vlib",
                need("vlib")?,
            ]);
            for c in list("cells")? {
                push(&["--cell", c]);
            }
            for r in list("refs")? {
                push(&["--ref", r]);
            }
            for (key, flag) in [
                ("pins", "--pins"),
                ("no_maestro", "--no-maestro"),
                ("analoglib", "--analoglib"),
            ] {
                if a.flag(key) {
                    push(&[flag]);
                }
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
        }
        "interop.virtuoso_push" => {
            push(&["virtuoso-push", &project]);
            for c in list("cells")? {
                push(&[&cell(&root.join(&base), c)]);
            }
            push(&["--host", need("host")?]);
            if let Some(v) = a.str("into") {
                push(&["--into", v]);
            }
            for (key, flag) in [
                ("overwrite", "--overwrite"),
                ("callbacks", "--callbacks"),
                ("core_cells", "--core-cells"),
            ] {
                if a.flag(key) {
                    push(&[flag]);
                }
            }
            for l in list("libs")? {
                push(&["--lib", l]);
            }
        }
        "pdk.fetch" => {
            let action = a.str("action").unwrap_or("enable");
            if !["enable", "fetch", "ls-remote"].contains(&action) {
                return Err(format!(
                    "pdk.fetch: action `{action}` is not enable, fetch or ls-remote"
                ));
            }
            push(&["ciel", action, "--pdk-family", need("family")?]);
            if a.str("root").is_some() {
                push(&["--pdk-root", &slash_path(&root.join(from_root("root")?))]);
            }
            for l in list("libs")? {
                push(&["-l", l]);
            }
            if let Some(v) = a.str("version") {
                push(&[v]);
            }
        }
        "pdk.models" => {
            push(&["pdk-models", "--root", need("root")?]);
            for e in list("entries")? {
                push(&["--entry", e]);
            }
            push(&[
                "--from",
                need("from")?,
                "--to",
                need("to")?,
                "-o",
                from_root("out")?,
            ]);
            notes_ok = true;
        }
        "pdk.scan" => {
            match need("action")? {
                "remote_script" => push(&["pdk-scan", "--remote-script"]),
                "scan" => {
                    push(&["pdk-scan", "--stdin", "--dialect", need("dialect")?]);
                    push(&["--entry", need("entry")?]);
                    if let Some(v) = a.str("section") {
                        push(&["--section", v]);
                    }
                    if let Some(v) = a.str("lib") {
                        push(&["--lib", v]);
                    }
                    stdin = Some(from_root("stdin_file")?.to_owned());
                }
                other => {
                    return Err(format!(
                        "pdk.scan: action `{other}` is not remote_script or scan"
                    ));
                }
            }
            stdout = Some(from_root("out_file")?.to_owned());
            any_status = true;
        }
        "pdk.remote_models" => {
            push(&[
                "pdk-remote-models",
                &slash_path(root),
                "--host",
                need("host")?,
            ]);
            for (key, flag) in [("family", "--family"), ("to", "--to"), ("out", "-o")] {
                if let Some(v) = a.str(key) {
                    push(&[flag, v]);
                }
            }
            notes_ok = true;
        }
        _ => return Err(format!("{tool}: this plugin has no such tool")),
    }
    files.retain(|f| !f.is_empty());
    if let Some(o) = &stdout {
        files.push(o.clone());
    }
    pl.files = files;
    pl.stdin = stdin;
    pl.stdout = stdout;
    pl.notes_ok = notes_ok;
    pl.any_status = any_status;
    Ok(pl)
}

/// `bench` as a cell file below `dir`: itself, or `<bench>.shbench` when only that exists.
fn cell(dir: &Path, bench: &str) -> String {
    if !dir.join(bench).exists() && dir.join(format!("{bench}.shbench")).exists() {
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
    plan: &Plan,
    reads_log: &Path,
    progress: &dyn Fn(&str),
) -> Result<(i32, String, String), String> {
    let argv = &plan.argv;
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let file = |f: &String, w: bool| {
        let p = root.join(f);
        if w {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            std::fs::File::create(&p).map(Stdio::from)
        } else {
            std::fs::File::open(&p).map(Stdio::from)
        }
        .map_err(|e| format!("{}: {e}", p.display()))
    };
    let stdin = plan
        .stdin
        .as_ref()
        .map_or(Ok(Stdio::null()), |f| file(f, false))?;
    let stdout = plan
        .stdout
        .as_ref()
        .map_or(Ok(Stdio::piped()), |f| file(f, true))?;
    let mut child = Command::new(exe)
        .args(argv)
        .current_dir(root)
        .env(crate::reads::ENV, reads_log)
        .stdin(stdin)
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", argv[0]))?;
    let mut so = child.stdout.take();
    let se = child.stderr.take().ok_or("no stderr")?;
    let (stdout, stderr) = std::thread::scope(|s| {
        let out = s.spawn(move || {
            let mut t = Vec::new();
            if let Some(so) = so.as_mut() {
                let _ = so.read_to_end(&mut t);
            }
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

/// A fresh file for one command's read log.
fn reads_log() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!(
        "sfy-reads-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The files the command logged in `log` (then removed) that are kit files: opened outside the
/// project, or under its `.schemify/pdks/` (an installed kit's cells), sorted, each once, at most
/// [`READS_MAX`]. The project's own cells and benches are the person's, not a kit's.
fn kit_reads(root: &Path, log: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let _ = std::fs::remove_file(log);
    let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let pdks = root.join(".schemify").join("pdks");
    let mut v: Vec<String> = text
        .lines()
        .filter(|l| {
            let p = Path::new(l);
            p.is_absolute() && (!p.starts_with(&root) || p.starts_with(&pdks))
        })
        .map(str::to_owned)
        .collect();
    v.sort();
    v.dedup();
    v.truncate(READS_MAX);
    v
}

/// `"reads":[…]` for an answer.
fn reads_json(reads: &[String]) -> String {
    let items: Vec<String> = reads.iter().map(|r| quote(r)).collect();
    format!("\"reads\":[{}]", items.join(","))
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
            "interop.xschem_export",
            &j(r#"{"project":"k/lib","cells":["."],"out":"../export/xschem"}"#),
        )
        .unwrap();
        assert_eq!(
            p.argv,
            ["xschem-export", "/p/k/lib", ".", "-o", "../export/xschem"]
        );
        let p = plan(
            root,
            "pdk.models",
            &j(r#"{"root":"/kit","entries":["a.lib","b.lib"],"from":"spice","to":"xyce","out":"k/export/xyce"}"#),
        )
        .unwrap();
        assert_eq!(
            p.argv,
            [
                "pdk-models",
                "--root",
                "/kit",
                "--entry",
                "a.lib",
                "--entry",
                "b.lib",
                "--from",
                "spice",
                "--to",
                "xyce",
                "-o",
                "k/export/xyce"
            ]
        );
        assert!(p.notes_ok && !p.any_status);
        let p = plan(
            root,
            "pdk.scan",
            &j(r#"{"action":"scan","dialect":"spice","entry":"/h/k.lib","lib":"t","stdin_file":".schemify/f.in","out_file":".schemify/f.out"}"#),
        )
        .unwrap();
        assert_eq!(
            p.argv,
            [
                "pdk-scan",
                "--stdin",
                "--dialect",
                "spice",
                "--entry",
                "/h/k.lib",
                "--lib",
                "t"
            ]
        );
        assert_eq!(p.stdin.as_deref(), Some(".schemify/f.in"));
        assert_eq!(p.stdout.as_deref(), Some(".schemify/f.out"));
        assert!(p.any_status);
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
            (
                "interop.xschem_export",
                r#"{"project":"k","cells":["."],"out":"../../x"}"#,
            ),
            (
                "pdk.scan",
                r#"{"action":"remote_script","out_file":"/tmp/x"}"#,
            ),
            ("pdk.scan", r#"{"action":"nope","out_file":"x"}"#),
            (
                "pdk.models",
                r#"{"root":"/k","entries":[],"from":"a","to":"b","out":"../x"}"#,
            ),
            ("nope", "{}"),
        ] {
            assert!(plan(root, t, &j(a)).is_err(), "{t} {a}");
        }
    }

    #[test]
    fn only_kit_files_are_reported() {
        let dir = std::env::temp_dir().join(format!("sfy-kit-reads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let root = dir.join("proj");
        let mine = root.join("lib/a.shprim");
        let kit = root.join(".schemify/pdks/f/v/lib/x.shprim");
        let outside = dir.join("kit/models.lib");
        let lines = [&outside, &mine, &kit, &outside, Path::new("rel/x")]
            .map(|p| p.to_str().unwrap())
            .join("\n");
        std::fs::write(&log, lines).unwrap();
        let got = kit_reads(&root, &log);
        assert_eq!(got, [outside.to_str().unwrap(), kit.to_str().unwrap()]); // sorted, once each
        assert!(!log.exists(), "the log is removed");
        assert_eq!(
            reads_json(&["/a".into(), "/b\"".into()]),
            r#""reads":["/a","/b\""]"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_text_keeps_its_tail() {
        let t = "é".repeat(TEXT_MAX);
        let c = clip(&t);
        assert!(c.len() <= TEXT_MAX && t.ends_with(&c));
        assert_eq!(tail("a\n\n b \nc", 2), "b; c");
    }
}
