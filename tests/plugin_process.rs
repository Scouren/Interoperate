//! `schemify-interop plugin` driven as Schemify's host does (process-plugin protocol): the
//! handshake, a Virtuoso export through its tool, a long `pdk.fetch` with progress lines (a
//! stand-in `ciel` first on `PATH`), and the refusals.
#![cfg(all(feature = "cli", unix))]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const INVERTER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/virtuoso/inverter"
);

struct Plugin {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Plugin {
    /// Starts the plugin for `root` with `path_first` ahead of `PATH`; returns it and its hello.
    fn start(root: &Path, path_first: Option<&Path>) -> (Plugin, String) {
        let mut path = std::env::var_os("PATH").unwrap_or_default();
        if let Some(p) = path_first {
            path = std::env::join_paths(
                std::iter::once(p.to_owned()).chain(std::env::split_paths(&path)),
            )
            .unwrap();
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_schemify-interop"))
            .arg("plugin")
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let to = child.stdin.take().unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        let mut p = Plugin { child, to, from };
        p.send(&format!(
            "{{\"abi\":1,\"root\":{:?},\"op_dir\":{:?}}}",
            root.to_str().unwrap(),
            root.join(".schemify/plugins/interop").to_str().unwrap()
        ));
        let hello = p.line();
        (p, hello)
    }

    fn send(&mut self, line: &str) {
        writeln!(self.to, "{line}").unwrap();
    }

    fn line(&mut self) -> String {
        let mut l = String::new();
        self.from.read_line(&mut l).unwrap();
        l.trim_end().to_owned()
    }

    /// Lines for request `id` up to and including its result or error.
    fn until_done(&mut self, id: u32) -> Vec<String> {
        let mut got = Vec::new();
        loop {
            let l = self.line();
            assert!(!l.is_empty(), "plugin closed: {got:?}");
            let done = l.contains("\"result\"") || l.contains("\"err\"");
            assert!(l.starts_with(&format!("{{\"id\":{id},")), "{l}");
            got.push(l);
            if done {
                return got;
            }
        }
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sfy-plugin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

#[test]
fn the_handshake_names_prefix_and_tools() {
    let root = scratch("hello");
    let (_p, hello) = Plugin::start(&root, None);
    assert!(
        hello.starts_with("{\"abi\":1,\"prefix\":\"interop\",\"functions\":[]"),
        "{hello}"
    );
    for t in [
        "interop.virtuoso_export",
        "interop.virtuoso_import",
        "interop.xschem_export",
        "interop.xschem_import",
        "pdk.fetch",
        "pdk.remote_models",
    ] {
        assert!(hello.contains(&format!("\"{t}\"")), "{t}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn virtuoso_export_writes_the_sfyx_and_its_report() {
    let root = scratch("export");
    copy_tree(Path::new(INVERTER), &root);
    let (mut p, _) = Plugin::start(&root, None);
    p.send(r#"{"id":1,"tool":"interop.virtuoso_export","args":{"bench":"demo/tb_inv","out":"export/tb_inv.sfyx"}}"#);
    let got = p.until_done(1);
    let last = got.last().unwrap();
    assert!(
        last.contains("\"result\"") && last.contains("export/tb_inv.report.md"),
        "{last}"
    );
    assert!(root.join("export/tb_inv.sfyx").is_file());
    assert!(root.join("export/tb_inv.report.md").is_file());
    p.send(r#"{"id":2,"tool":"interop.virtuoso_export","args":{"bench":"demo/missing","out":"export/x.sfyx"}}"#);
    let bad = p.until_done(2);
    assert!(bad.last().unwrap().contains("\"err\""), "{bad:?}");
    p.send(r#"{"id":3,"tool":"interop.nothing","args":{}}"#);
    assert!(p.until_done(3).last().unwrap().contains("no such tool"));
    let _ = std::fs::remove_dir_all(&root);
}

/// A `ciel` that prints version ids on stdout and its steps on stderr, slowly.
fn fake_ciel(bin: &Path) {
    std::fs::create_dir_all(bin).unwrap();
    let f = bin.join("ciel");
    std::fs::write(
        &f,
        "#!/bin/sh\nif [ \"$1\" = ls-remote ]; then echo v2; echo v1; exit 0; fi\n\
         echo \"step one $*\" >&2; sleep 0.3; echo \"step two\" >&2; sleep 0.3\n\
         echo done\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn pdk_fetch_streams_progress_then_answers() {
    let root = scratch("fetch");
    let bin = root.join("bin");
    fake_ciel(&bin);
    let (mut p, _) = Plugin::start(&root, Some(&bin));
    p.send(r#"{"id":4,"tool":"pdk.fetch","args":{"action":"ls-remote","family":"sky130"}}"#);
    let got = p.until_done(4);
    assert!(got.last().unwrap().contains("v2\\nv1\\n"), "{got:?}");
    p.send(r#"{"id":5,"tool":"pdk.fetch","args":{"family":"sky130","root":".schemify/pdks/sky130/v1/root","libs":["a"],"version":"v1"}}"#);
    let got = p.until_done(5);
    let progress: Vec<_> = got.iter().filter(|l| l.contains("\"progress\"")).collect();
    assert!(progress.len() >= 2, "{got:?}");
    assert!(
        progress[0].contains("step one enable --pdk-family sky130 --pdk-root "),
        "{}",
        progress[0]
    );
    assert!(got.last().unwrap().contains("\"result\""), "{got:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_failing_ciel_is_an_error_with_its_last_lines() {
    let root = scratch("fail");
    let bin = root.join("bin");
    fake_ciel(&bin);
    let (mut p, _) = Plugin::start(&root, Some(&bin));
    std::fs::write(
        bin.join("ciel"),
        "#!/bin/sh\necho 'network unreachable' >&2\nexit 3\n",
    )
    .unwrap();
    p.send(r#"{"id":6,"tool":"pdk.fetch","args":{"family":"sky130","version":"v1"}}"#);
    let last = p.until_done(6).pop().unwrap();
    assert!(
        last.contains("\"err\"") && last.contains("exit 3") && last.contains("network unreachable"),
        "{last}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pdk_scan_writes_its_output_to_a_file_and_answers_with_the_status() {
    let root = scratch("scan");
    let (mut p, _) = Plugin::start(&root, None);
    p.send(r#"{"id":7,"tool":"pdk.scan","args":{"action":"remote_script","out_file":".schemify/scan/script.sh"}}"#);
    let last = p.until_done(7).pop().unwrap();
    assert!(
        last.contains("\"status\":0") && last.contains(".schemify/scan/script.sh"),
        "{last}"
    );
    assert!(
        !std::fs::read_to_string(root.join(".schemify/scan/script.sh"))
            .unwrap()
            .is_empty()
    );
    // A path outside the project is refused before anything runs.
    p.send(r#"{"id":8,"tool":"pdk.scan","args":{"action":"remote_script","out_file":"../x"}}"#);
    assert!(
        p.until_done(8)
            .pop()
            .unwrap()
            .contains("must stay inside the project")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The package at the repository root (what the store installs): a canonical manifest whose
/// shared shim (the app's pyshim.wasm) starts `schemify-interop plugin` as its child, and tool rows that are exactly the tools the plugin declares.
#[test]
fn the_root_package_declares_the_tools_the_plugin_answers() {
    let manifest = include_str!("../schemify.project");
    let doc = schemify_format::parse(manifest.as_bytes()).expect("parses");
    assert_eq!(schemify_format::write(&doc), manifest, "canonical");
    let grants = manifest
        .lines()
        .filter(|l| l.starts_with("  grant "))
        .count();
    assert!(
        grants <= 16,
        "a store listing allows 16 grants, this asks {grants}"
    );
    for want in [
        "plugin interop path pyshim.wasm",
        "  grant spawn:schemify-interop",
        "  child schemify-interop plugin",
        "  prefix interop",
        "  tools tools.records",
        "  skill skill.md",
    ] {
        assert!(manifest.lines().any(|l| l == want), "{want}");
    }
    let rows: Vec<&str> = include_str!("../tools.records")
        .lines()
        .filter_map(|l| l.strip_prefix("tool "))
        .collect();
    let root = scratch("rows");
    let (_p, hello) = Plugin::start(&root, None);
    for t in &rows {
        assert!(
            hello.contains(&format!("\"{t}\"")),
            "{t} is no tool of the plugin"
        );
    }
    let declared = hello
        .split("\"tools\":[")
        .nth(1)
        .unwrap()
        .matches(',')
        .count()
        + 1;
    assert_eq!(declared, rows.len(), "{hello}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The answer's `"reads"` list, in order.
fn reads_of(line: &str) -> Vec<String> {
    let at = line.find("\"reads\":[").expect("an answer carries reads") + "\"reads\":[".len();
    let body = &line[at..at + line[at..].find(']').unwrap()];
    body.split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_matches('"').to_owned())
        .collect()
}

#[test]
fn answers_name_the_kit_files_the_command_opened_and_not_the_projects_own() {
    // A kit outside the project: pdk.models opens its files, every one is reported.
    let root = scratch("reads");
    let kit = scratch("reads-kit");
    copy_tree(
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pdk_scan/spectre"
        )),
        &kit,
    );
    let (mut p, _) = Plugin::start(&root, None);
    let args = format!(
        r#"{{"id":1,"tool":"pdk.models","args":{{"root":{:?},"entries":["top.scs"],"from":"spectre","to":"spice","out":"out/models"}}}}"#,
        kit.to_str().unwrap()
    );
    p.send(&args);
    let last = p.until_done(1).pop().unwrap();
    let reads = reads_of(&last);
    assert!(reads.iter().any(|r| r.ends_with("/top.scs")), "{last}");
    assert!(reads.len() >= 2, "the included files too: {last}");
    assert!(
        reads
            .iter()
            .all(|r| r.starts_with(kit.canonicalize().unwrap().to_str().unwrap())),
        "{reads:?}"
    );
    // A failure still says what it read (here: nothing).
    p.send(r#"{"id":2,"tool":"pdk.models","args":{"root":"/nonexistent-kit","entries":["a"],"from":"spectre","to":"spice","out":"out/x"}}"#);
    let last = p.until_done(2).pop().unwrap();
    assert!(reads_of(&last).is_empty(), "{last}");
    // The project's own cells are the person's: an export reads them and reports none.
    let proj = scratch("reads-proj");
    copy_tree(Path::new(INVERTER), &proj);
    let (mut q, _) = Plugin::start(&proj, None);
    q.send(r#"{"id":3,"tool":"interop.virtuoso_export","args":{"bench":"demo/tb_inv","out":"export/tb.sfyx"}}"#);
    let last = q.until_done(3).pop().unwrap();
    assert!(
        last.contains("\"result\"") && reads_of(&last).is_empty(),
        "{last}"
    );
    // An installed kit's cells (under .schemify/pdks) are kit files, even inside the project.
    let installed = proj.join(".schemify/pdks/fam/v1/lib");
    copy_tree(&proj.join("analogLib"), &installed.join("analogLib"));
    std::fs::write(
        installed.join("schemify.project"),
        "schemify 1 project\n\nlib analogLib path analogLib\n",
    )
    .unwrap();
    q.send(r#"{"id":4,"tool":"interop.xschem_export","args":{"project":".schemify/pdks/fam/v1/lib","cells":["."],"out":"../export/xschem"}}"#);
    let last = q.until_done(4).pop().unwrap();
    let reads = reads_of(&last);
    assert!(
        reads
            .iter()
            .any(|r| r.contains("/.schemify/pdks/fam/v1/lib/analogLib/")),
        "{last}"
    );
    for d in [&root, &kit, &proj] {
        let _ = std::fs::remove_dir_all(d);
    }
}
