//! The job subcommands (`virtuoso-export`, `virtuoso-import`, `xschem-export`,
//! `install-skill`): arguments → a `job::Command`, run against the file system.

use super::*;

/// Runs job subcommand `cmd` on `args`: 0 written, 1 refused, 2 a usage or I/O error.
pub(super) fn job(cmd: &str, args: &[String]) -> u8 {
    match job_command(cmd, args) {
        Some((project, c)) => match drive(&project, &mut crate::job::Job::new(c)) {
            Ok(_) => 0,
            Err(code) => code,
        },
        None => {
            eprintln!("{JOB_USAGE}");
            2
        }
    }
}

pub(super) const JOB_USAGE: &str = "\
usage: schemify-interop virtuoso-export <project-dir> <cell-file|dir>... -o <file.sfyx> [--core-cells] [--lib L=V]...
       schemify-interop virtuoso-import <project-dir> <file.sfyx> [--analoglib] [--lib L=V]...
       schemify-interop virtuoso-pull <project-dir> --host <ssh name> --vlib <lib> [--cell <cell>]... [--ref <vlib>]... [--no-maestro] [--analoglib] [--lib L=V]...
       schemify-interop virtuoso-push <project-dir> <cell-file|dir>... --host <ssh name> [--into <vlib>] [--overwrite] [--callbacks] [--core-cells] [--lib L=V]...
       schemify-interop xschem-export <project-dir> <cell-file|dir>... -o <out-dir>
       schemify-interop xschem-import <lib-dir>... [--root <dir>]... [--models <file>[:<section>]]... [--spiceinit <file>] [--tech <file>] [--cdf <dump>] [--xschemrc <file>]... [--no-core] -o <out-dir>
       schemify-interop install-skill <dir>
       schemify-interop pdk-derived <project-dir> <char.sfyx>
       schemify-interop virtuoso-refresh <project-dir> --scratch <lib> -o <dir> | --apply <dir>
       schemify-interop pdk-scan --protocol | --remote-script | [--stdin] --root <dir> --entry <path> --dialect spice|hspice|spectre [--section <s>] [--lib <name>]
       schemify-interop pdk-map --scan <dir> (--dump <cdfnames.sfyx> | --host <ssh name> --vlib <lib>...) [--lib <name>] -o <interop.map>
       schemify-interop pdk-map --remote-script --vlib <lib>...
       schemify-interop pdk-models [--host <ssh name>] --root <dir> --entry <relpath>... --from <d> --to <d> -o <outdir>   (d: ngspice|espice|xyce|ltspice|hspice|spectre|vacask)
       schemify-interop pdk-remote-models <project-dir> --host <[user@]host> [--family <f>] [--to <simulator>] [-o <host dir>]
       schemify-interop maestro-results <project-dir> <dump.sfyx> <bench.shbench>
       schemify-interop layout-export <project-dir> <bundle-dir>
       schemify-interop layout-import <project-dir> <lib>/<cell>[/<view>] -o <bundle-dir>
       schemify-interop ciel <args>...
       schemify-interop plugin    (Schemify's process-plugin protocol on stdin/stdout)
(cell files, .sfyx paths and output paths are relative to <project-dir>; a directory names every
cell file under it)";

/// Parses the arguments of a job subcommand into (project directory, command).
pub(super) fn job_command(cmd: &str, args: &[String]) -> Option<(PathBuf, crate::job::Command)> {
    use crate::job::Command;
    use crate::virtuoso::{ExportOptions, ImportOptions};
    if cmd == "install-skill" {
        let [dir] = args else { return None };
        return Some((
            PathBuf::from(dir),
            Command::InstallSkill { dir: String::new() },
        ));
    }
    let (project, rest) = args.split_first()?;
    let mut paths = Vec::new();
    let mut out = None;
    let mut iopts = ImportOptions::default();
    // Export defaults to analogLib masters (§6.5): what ADE users place; `--core-cells`
    // keeps the `schemify_core` mirror cells.
    let mut opts = ExportOptions {
        producer: format!("schemify-interop {}", env!("CARGO_PKG_VERSION")),
        analoglib: true,
        ..ExportOptions::default()
    };
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = Some(it.next()?.clone()),
            "--analoglib" => {
                opts.analoglib = true;
                iopts.analoglib = true;
            }
            "--core-cells" => opts.analoglib = false,
            "--lib" => {
                // Export: Schemify library L → Virtuoso library V. Import: Virtuoso V → Schemify L.
                let (l, v) = it.next()?.split_once('=')?;
                opts.lib_map.insert(l.to_owned(), v.to_owned());
                iopts.lib_map.insert(v.to_owned(), l.to_owned());
            }
            f if f.starts_with("--") => return None,
            p => paths.push(p.replace('\\', "/")),
        }
    }
    // A directory names every cell file under it (a whole library: the PDK store exports an
    // install whose cells it cannot list).
    if cmd.ends_with("-export") {
        let root = Path::new(project);
        let mut all = Vec::new();
        for p in paths {
            let dir = root.join(&p);
            if dir.is_dir() {
                let mut found = Vec::new();
                walk_cells(&dir, &mut found);
                all.extend(
                    found
                        .iter()
                        .map(|f| slash(f.strip_prefix(root).unwrap_or(f))),
                );
            } else {
                all.push(p);
            }
        }
        paths = all;
    }
    let c = match cmd {
        "virtuoso-export" if !paths.is_empty() => Command::VirtuosoExport {
            tops: paths,
            out: out?,
            opts,
        },
        "virtuoso-import" if paths.len() == 1 && out.is_none() => Command::VirtuosoImport {
            sfyx: paths.remove(0),
            opts: iopts,
        },
        "xschem-export" if !paths.is_empty() => Command::XschemExport {
            tops: paths,
            out_dir: out?,
        },
        _ => return None,
    };
    Some((PathBuf::from(project), c))
}

/// Runs `job` against the file system under `project` and prints its summary: the files
/// written, or the exit status, 1 refused (problems printed) or 2 an I/O error.
pub(super) fn drive(
    project: &Path,
    job: &mut crate::job::Job,
) -> Result<Vec<(String, Vec<u8>)>, u8> {
    use crate::job::Step;
    loop {
        match job.step() {
            Step::Read(paths) => {
                for p in paths {
                    let path = project.join(&p);
                    let bytes = if path.ends_with(project::OLD) {
                        match project::read(path.parent().unwrap_or(project)) {
                            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                                eprintln!("schemify-interop: {e}");
                                return Err(1);
                            }
                            got => got.ok(),
                        }
                    } else {
                        crate::reads::read(path).ok()
                    };
                    job.supply(&p, bytes);
                }
            }
            Step::List(dirs) => {
                for d in dirs {
                    let listing = list(&project.join(&d));
                    job.supply(&d, listing);
                }
            }
            Step::Done { writes, summary } => {
                for (p, b) in &writes {
                    let path = project.join(p);
                    if let Some(dir) = path.parent()
                        && let Err(e) = std::fs::create_dir_all(dir)
                    {
                        eprintln!("schemify-interop: {}: {e}", dir.display());
                        return Err(2);
                    }
                    let wrote = match path.parent() {
                        Some(dir) if path.ends_with(project::OLD) => project::write(dir, b),
                        _ => std::fs::write(&path, b),
                    };
                    if let Err(e) = wrote {
                        eprintln!("schemify-interop: {}: {e}", path.display());
                        return Err(2);
                    }
                }
                println!("{summary}");
                return Ok(writes);
            }
            Step::Failed(problems) => {
                for p in problems {
                    eprintln!("schemify-interop: {p}");
                }
                return Err(1);
            }
        }
    }
}

/// The files under `dir` as the host's `fs_list` answers ([`crate::job::Step::List`]);
/// `None` when it is not a directory.
fn list(dir: &Path) -> Option<Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<u8>) {
        let Ok(entries) = std::fs::read_dir(d) else {
            return;
        };
        let mut v: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !n.starts_with('.') && n != "target")
            })
            .collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Ok(rel) = p.strip_prefix(base) {
                out.extend_from_slice(slash(rel).as_bytes());
                out.push(b'\n');
            }
        }
    }
    let mut out = Vec::new();
    dir.is_dir().then(|| walk(dir, dir, &mut out))?;
    Some(out)
}
