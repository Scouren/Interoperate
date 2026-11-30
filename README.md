# interop: Schemify ⇄ Cadence Virtuoso and xschem

Use Schemify as your schematic editor while your team stays in Cadence Virtuoso, and move
designs to and from xschem. `interop` is a [Schemify](https://github.com/Scouren/Schemify-Plugins)
plugin (`interop.wasm`, loaded by the editor) and a command-line tool, `schemify-interop`,
that runs the same conversions without the editor.

- **One command each way.** `virtuoso-pull` and `virtuoso-push` move a library between a
  Virtuoso host and a Schemify project over one ssh connection, with nothing installed on the
  host. A small test library pulls in about 15 s and pushes in 7 to 12 s.
- **Unchanged means unchanged.** A cellview you did not edit goes back exactly as Virtuoso
  drew it. Only what you edited is redrawn.
- **Every loss is written down.** Each conversion writes a report of what did not cross one
  to one, with a reason ([What does not cross](#what-does-not-cross)).
- **A PDK can stay on its host.** A pull leaves its devices there unless you name its
  library, and its models are converted for your simulator where they are.
- **Nothing Cadence-made is linked or shipped.** Virtuoso runs one SKILL file, `schemify.il`,
  that dumps and loads a plain data file (`.sfyx`). All translation happens in Schemify, in
  tested Rust code. The SKILL side only moves data, and its data is never evaluated
  (`lineread`).

| Direction | What crosses |
|---|---|
| Virtuoso → Schemify | cells (symbol, schematic, CDF parameters, Verilog-A/Verilog views), PDK libraries (symbols, CDF, simInfo → netlist templates), maestro setups (variables, analyses, corners, outputs, specs) |
| Schemify → Virtuoso | the same, plus gm/Id sizing intent that is solved on the target PDK (PDK-agnostic flow) |
| xschem → Schemify | designs and PDK device libraries (`interop.xschem_import`, `schemify-interop xschem-import`) |
| Schemify → xschem | `.sch`/`.sym`, core devices onto xschem's `devices/` symbols |

## Contents

- [Quick start](#quick-start)
- [Requirements](#requirements)
- [Install](#install)
- [Commands](#commands)
- [Virtuoso](#virtuoso):
  [one command each way](#one-command-each-way) ·
  [bring a design](#bring-a-design-from-virtuoso) ·
  [send your edits](#send-your-edits-to-virtuoso) ·
  [PDK mirror](#bring-a-pdk-into-schemify-mirror) ·
  [derived parameters](#derived-parameters-cdf-callbacks) ·
  [testbenches](#testbenches-and-ade-maestro) ·
  [`interop.map`](#different-libraries-for-the-same-devices-interopmap) ·
  [first time](#first-time-with-virtuoso)
- [xschem](#xschem)
- [PDKs that stay on their host](#pdks-that-stay-on-their-host):
  [scan](#pdk-scan) · [map](#pdk-map) · [models](#pdk-models)
- [What does not cross](#what-does-not-cross)
- [How this is tested without Virtuoso](#how-this-is-tested-without-virtuoso)
- [Development](#development) · [Support](#support) · [License](#license)

## Quick start

Virtuoso runs on a host you reach as `ssh pdkhost`, and it has a library `myLib`:

```sh
cargo install --git https://github.com/Scouren/Interoperate --features cli

# Virtuoso → Schemify: the cells land in proj/myLib/
schemify-interop virtuoso-pull proj --host pdkhost --vlib myLib

# ... edit proj/myLib in Schemify ...

# Schemify → Virtuoso: into an existing scratch library first
schemify-interop virtuoso-push proj myLib --host pdkhost --into scratchLib
```

The pull prints what it imported and how long the host part took, and the push prints the
loader's log, which ends in `PASS` or `FAIL`:

```text
Virtuoso import: 12 files, 3 report rows (.schemify/virtuoso/myLib.report.md)
schemify-interop: virtuoso-pull: 15.4 s on pdkhost
```

Read the report: it lists everything that did not cross one to one. When the scratch copy
looks right, push into the design library with `--overwrite` (without it, a cellview that
already exists is left alone and the command exits 1).

If `virtuoso` is not on the host's login `PATH`, or its `cds.lib` is not in the login
directory, set `SFY_CADENCE_ENV` and `SFY_CDS_DIR` ([One command each way](#one-command-each-way)).
No ssh to the Virtuoso machine: do the same [by hand](#bring-a-design-from-virtuoso) with
`SfyExport` and `SfyImport`.

From xschem, no host is involved:

```sh
schemify-interop xschem-import path/to/xschem_lib -o imported
```

It writes `imported/<lib>/<cell>.<ext>`, a `schemify.project` and `import-report.md`
([xschem](#xschem)).

## Requirements

| For | You need |
|---|---|
| The plugin | Schemify. Interop ships inside it; see [Install](#install) for the grants and fuel. |
| The command line | Rust 1.95 or newer (`cargo install`), or Nix (`nix run`). CI runs the suite on Linux, macOS and Windows. |
| `virtuoso-pull`, `virtuoso-push`, `pdk-map --host` | `ssh` to a host where `virtuoso` starts in batch with a license. Nothing is installed there. |
| `pdk-models --host`, `pdk-remote-models` | `schemify-interop` on the kit's host, on the login `PATH` or in `~/.local/bin` |
| `ciel` | `python3`, unless `ciel` is on `PATH` |

xschem is not needed to convert, only by the tests that netlist with it. The live kit's
netlist checks were made on one Virtuoso release ([live/README.md](live/README.md)); on
another release, run the [first-time check](#first-time-with-virtuoso): every log names the
functions the release lacks.

## Install

### The plugin

For yourself, in every project: add it to your Schemify config (`init.lua`) and run
`schemify pack sync`:

```lua
schemify.pack.add {
  { src = "https://github.com/Scouren/Interoperate", name = "interop",
    grant = { "read_project", "write_project",
              "read:ANALOG_ROOT", "read:XSCHEM_LIBRARY", "read:PDK_ROOT" },
    fuel = 100000000000 },
}
```

The `read:<NAME>` grants are for the xschem import only: each lets the plugin read (never
write) under the directory environment variable `<NAME>` names, as `${NAME}/…` paths
([xschem](#xschem) below). Leave out the ones you do not use; the other commands need only
`read_project` and `write_project`.

Interop ships inside Schemify, off until your config names it: that spec (the repository,
no pin) loads the built-in copy, with no clone. `rev = "<commit>"` makes it a git package at
that commit of this repository instead, and `version = "v0.1.0"` at that release tag
([config.md](https://github.com/Scouren/Schemify-Plugins/blob/main/docs/spec/config.md)).

Interop is not in the Schemify store index yet; `listing` in this repository is its store
entry, and `schemify plugin check .` passes on it.

For one project (so everyone who opens it gets the plugin): name an init file in the project
manifest's header and add the plugin there. A project manifest's own `plugin` records are not
loaded.

```
schemify 1 project
  init project.lua
```

```lua
-- project.lua (or the store's Install button: Schemify asks for the grants below)
schemify.pack.add {
  { src = "https://github.com/Scouren/Interoperate", name = "interop",
    grant = { "run_process", "read_project", "write_project", "network",
              "spawn:ciel", "spawn:ssh", "read:HOME", "read:SSH_AUTH_SOCK" } },
}
```

The package at this repository's root (`schemify.project`, `tools.records`) is a *process plugin*:
Schemify starts `schemify-interop plugin` (the program on `PATH`: `nix run`, or `cargo install`)
and talks to it over stdio. It adds the agent tools `interop.*` and answers the PDK store's
`pdk.*` steps. Without it installed the store says "install Interoperate to <action>". The grants
of the manifest are what the child may see (`read:NAME` variables) and do (`run_process` is the
person's consent to start a program).

The older wasm guest is still built (`./build.sh`; manifest `wasm/schemify.project`). To pin it:
copy `interop.wasm` and `wasm/schemify.project` into `plugins/interop/` and use
`{ path = "plugins/interop", name = "interop", grant = { … }, fuel = 100000000000 }`. Each
person who opens the project trusts it once before its plugins load.

`fuel` is the per-event instruction budget ([plugin-abi §2](https://github.com/Scouren/Schemify-Plugins/blob/main/docs/spec/plugin-abi.md)). The default, 10^8, is too small for
a conversion of a real design (a Virtuoso export of a small project with a PDK needed about
10^11), so give the ceiling, 10^11: with more fuel than the default the plugin runs on a worker
thread and the editor does not freeze while it converts. A conversion that runs out says so in
the status line (`interop: command interop.virtuoso_export: out of fuel (budget N), …`).

In the editor the File menu gains **Export to Virtuoso (.sfyx)…**, **Import from Virtuoso
(.sfyx)…**, **Export to xschem…**, **Import from xschem…** and **Write Virtuoso SKILL bridge
(schemify.il)**.

### The command line

```sh
cargo install --git https://github.com/Scouren/Interoperate --features cli
nix run github:Scouren/Interoperate -- <command> ...      # without installing
```

Release binaries are built for each version tag (`release.yml`, as a draft release).

## Commands

| Command | Does |
|---|---|
| `virtuoso-pull` | Dumps a Virtuoso library over ssh and imports it ([one command each way](#one-command-each-way)) |
| `virtuoso-push` | Exports cells and loads them into Virtuoso over ssh |
| `virtuoso-import` | Imports a `.sfyx` dump ([bring a design](#bring-a-design-from-virtuoso)) |
| `virtuoso-export` | Writes cells as a `.sfyx` for `SfyImport` ([send your edits](#send-your-edits-to-virtuoso)) |
| `install-skill` | Writes `schemify.il` and the probe `sfy_probe.il` |
| `pdk-derived`, `virtuoso-refresh` | Callback-derived parameters ([derived parameters](#derived-parameters-cdf-callbacks)) |
| `maestro-results` | A Maestro history as a Schemify run (refuses for now: [What does not cross](#what-does-not-cross)) |
| `layout-export`, `layout-import` | Layout views as GDS for KLayout ([What does not cross](#what-does-not-cross)) |
| `xschem-import`, `xschem-export` | [xschem](#xschem) |
| `pdk-scan` | A kit's device interface as Schemify cells ([PDK scan](#pdk-scan)) |
| `pdk-map` | `interop.map` rows from the kit's own Virtuoso cells ([PDK map](#pdk-map)) |
| `pdk-models` | A kit's model files in another simulator's dialect ([PDK models](#pdk-models)) |
| `pdk-remote-models` | The same for a project's remote kit, written into its `set PDK_MODELS` |
| `ciel` | Runs ciel: from `PATH`, else a private copy pinned to 3.2.0 |

The full synopsis (`schemify-interop` with no command prints the same usage):

```text
schemify-interop virtuoso-export <project> <cell-file|dir>... -o <file.sfyx> [--lib L=V]... [--core-cells]
schemify-interop virtuoso-import <project> <file.sfyx> [--lib L=V]... [--analoglib]
schemify-interop virtuoso-pull   <project> --host <ssh name> --vlib <lib> [--cell <cell>]... [--ref <vlib>]... [--no-maestro] [--analoglib] [--lib L=V]...   (one command each way, below)
schemify-interop virtuoso-push   <project> <cell-file|dir>... --host <ssh name> [--into <vlib>] [--overwrite] [--callbacks] [--core-cells] [--lib L=V]...
schemify-interop xschem-export   <project> <cell-file|dir>... -o <dir>
schemify-interop xschem-import   <lib-dir>... -o <out-dir> [--root <dir>]... [--models <file>[:<section>]]... [--xschemrc <file>]...
                                 [--spiceinit <file>] [--tech <file>] [--cdf <dump>] [--no-core]   (spec import.md)
schemify-interop install-skill   <dir>
schemify-interop pdk-derived     <project> <char.sfyx>                   (derived parameters, below)
schemify-interop virtuoso-refresh <project> --scratch <lib> -o <dir> | --apply <dir>
schemify-interop maestro-results <project> <dump.sfyx> <bench.shbench>   (Maestro results, below)
schemify-interop layout-export   <project> <bundle-dir>                  (layout views, below)
schemify-interop layout-import   <project> <lib>/<cell>[/<view>] -o <bundle-dir>
schemify-interop pdk-scan        [--stdin] --root <dir> --entry <file> --dialect spice|hspice|spectre [--section S] [--lib L] | --remote-script | --protocol   (PDK scan below)
schemify-interop pdk-map         --scan <dir> (--dump <cdfnames.sfyx> | --host <ssh name> --vlib <lib>...) [--lib <name>] -o interop.map | --remote-script --vlib <lib>...   (PDK map below)
schemify-interop pdk-models      [--host <ssh name>] --root <dir> --entry <relpath>... --from <d> --to <d> -o <outdir>   (d: ngspice|espice|xyce|ltspice|hspice|spectre|vacask; PDK models below)
schemify-interop pdk-remote-models <project> --host <[user@]host> [--family <f>] [--to <simulator>] [-o <host dir>]   (a remote kit's models for the project's simulator, below)
schemify-interop ciel            <args>...      (ciel from PATH, else a private venv pinned to ciel 3.2.0 under Schemify's data directory, <data>/tools/ciel-3.2.0; needs python3; install output on stderr, ciel's exit status)
schemify-interop plugin                         (Schemify's process-plugin protocol on stdio: tools `interop.virtuoso_export`, `interop.virtuoso_import`, `interop.xschem_export`, `interop.xschem_import`, and the long jobs `pdk.fetch` (ciel enable, fetch, ls-remote; its steps as progress lines) and `pdk.remote_models`; relative paths are the project's)
```

Paths after `<project>` are relative to it, and a directory stands for every cell file under
it. Each conversion writes a report next to its output (`<name>.report.md`, `.report.txt`): everything that did not cross one to one, with a reason.

## Virtuoso

### One command each way

When Virtuoso runs on a host you reach with ssh, two commands do what the by-hand steps
below do:

```
schemify-interop virtuoso-pull <project> --host <ssh name> --vlib <lib> [--cell <cell>]... [--ref <vlib>]... [--no-maestro] [--analoglib] [--lib L=V]...
schemify-interop virtuoso-push <project> <cell-file|dir>... --host <ssh name> [--into <vlib>] [--overwrite] [--callbacks] [--core-cells] [--lib L=V]...
```

Each opens one ssh connection (`ssh <host> sh -s`) and installs nothing on the host: the
script it sends carries `schemify.il`, starts Virtuoso in batch, and removes its temporary
directory when done. Each prints on stderr how long the host part took.

- `virtuoso-pull` runs `SfyExport` on `<lib>` (the `--cell` cells, or every cell;
  `--no-maestro` leaves the maestro setups out), then imports the dump as `virtuoso-import`
  does. The dump and its report stay in the project as `.schemify/virtuoso/<lib>.sfyx` and
  `<lib>.report.md`.
- `virtuoso-push` exports the cells as `virtuoso-export` does, to
  `.schemify/virtuoso/push.sfyx` with its report, and runs `SfyImport` on the host: into
  `--into <vlib>`, else into the libraries the records name; `--overwrite` and `--callbacks`
  set `?overwrite t` and `?callbacks t`. It prints the load's log. Without `--overwrite`, a
  cellview or CDF that already exists in Virtuoso is left alone: the log refuses it, the
  command says how many and exits 1. The OCEAN scripts the export writes are not sent.

Only masters from `analogLib`, `basic` and the `--ref` libraries leave the host, with their
symbols and CDF. So a PDK's devices stay on the host unless you name their library. An instance of a master that was not dumped
keeps that master. If `interop.map` sends the master to a local cell, the instance goes there
as usual. If not, the import report has one `needs_review:master` row per such master, and the
pull's summary counts them per library and prints the `--ref` flags that would bring them. To
dump the masters of `myPdk` too, if you may copy that PDK's symbols and CDF:

```sh
schemify-interop virtuoso-pull proj --host pdkhost --vlib myLib --ref myPdk
```

The host side reads the same variables as `pdk-map --host` (table under [PDK map](#pdk-map)):
`SFY_CADENCE_ENV` (the Cadence setup script), `VIRTUOSO`, `CDS_LIC_FILE`, `CDS_LIC_ONLY`,
`SFY_CDS_DIR` (the directory whose `cds.lib` defines the libraries) and
`SFY_VIRTUOSO_TIMEOUT`. Relative paths are relative to the login directory:

```sh
SFY_CADENCE_ENV=cad/setup.csh SFY_CDS_DIR=work schemify-interop virtuoso-push proj myLib --host pdkhost --into scratchLib
```

Exit status: 0 done, 1 something was refused (on the host, or by the import or export), 2 a
usage error, or ssh or Virtuoso did not run. When Virtuoso does not start, the message names
the variables to set.

### Bring a design from Virtuoso

`SfyExport("/tmp/amp.sfyx" "myLib" list("amp" "amp_tb"))` dumps the cells. The default
`?ref t` adds every master they use from other libraries, such as PDK and analogLib devices;
`?ref list("analogLib" "basic")` adds only the masters of those libraries.
`?maestro t`, also the default, adds the testbenches' maestro setups. Then run
`schemify-interop virtuoso-import <project> amp.sfyx`.

Re-importing later merges with your files. Virtuoso owns the drawing, the instance parameters,
the CDF parameters and the maestro setup. Schemify keeps what Virtuoso has no field for:

- docs and variables,
- parameter bounds,
- waivers and constraints,
- ngspice formats,
- configs, sweeps, Monte Carlo and optimizer records.

A waiver whose instance is gone is dropped, and the report says so.

### Send your edits to Virtuoso

`schemify-interop virtuoso-export <project> lib/amp.shcomp -o amp.sfyx`, then in Virtuoso:
`SfyImport("/abs/amp.sfyx" ?overwrite t)`. Add `?callbacks t` to run the PDK's CDF callbacks
after setting parameters, as the Edit Properties form does. The loader then logs every value
the PDK clamped.

Each schematic is checked with `schCheck` and saved only when the check is clean.
`<file>.sfyx.log` lists every created object, every refusal and the result (`PASS`/`FAIL`).

Cellviews you did not change in Schemify since they came from Virtuoso are left exactly as
Virtuoso drew them, including fonts, label justification and instance-label styles. Only what
you edited is redrawn. Object identity rides on `schemifyId` properties, so round trips give
clean Schemify diffs.

### Bring a PDK into Schemify (mirror)

In Virtuoso: `SfyExportLib("/tmp/demopdk.sfyx" "demopdk")`. In Schemify:
`schemify-interop virtuoso-import <project> demopdk.sfyx`. You get a library `demopdk/` with
one `.shprim` per device: the same symbol, pins and CDF parameters (as Schemify parameters
with units and choices), and Spectre and CDL templates built from simInfo. Designs that place
these cells export back to the real PDK cells by name, so geometry and parameters match exactly.

To simulate with ngspice in Schemify, give each mirror device a `format spice` template, or add
`spice "…"` to its row in `interop.map`. Formats you add survive later re-imports. A commercial
PDK's mirror holds its symbols and parameter names: keep that library out of public repositories.

### Derived parameters (CDF callbacks)

A PDK's CDF callbacks derive netlisted parameters (`ad`, `pd`, `nrd`, …) from the ones you
set. Only Virtuoso runs them, so Schemify never computes these values: it keeps Virtuoso's.

1. Find which parameters are derived, once per PDK: in Virtuoso,
   `SfyCharacterize("/tmp/char.sfyx" "demopdk" list("nmos_demo" "pmos_demo") "scratchLib")`
   (a few probes per device on a throwaway schematic; the file names the PDK's parameters,
   so it stays on your machine). Then `schemify-interop pdk-derived <project> char.sfyx`
   marks them on the mirror cells (`vderived`).
2. Each instance then carries Virtuoso's values (`cached`) from the import. Resize it in
   Schemify and they are stale: Run is blocked (`E039`) and an export leaves them to the
   callbacks (`SfyImport ?callbacks t`), whose values the next import brings back.
3. To refresh them without sending the design: `schemify-interop virtuoso-refresh <project> --scratch scratchLib -o refresh/` writes `refresh/refresh.il`; load it in
   Virtuoso after `schemify.il` (it measures the stale instances' sizes on a scratch
   schematic and touches no design), then `schemify-interop virtuoso-refresh <project>
   --apply refresh/`.

### Testbenches and ADE (maestro)

A `.shbench` exports as the testbench schematic plus a maestro view with one test (Spectre):

| Schemify bench | Maestro |
|---|---|
| `var` | design variable (values in Spectre syntax: `1meg` → `1M`) |
| a `sweep` named after its var | the variable's comma list of points |
| `corner` (`lib`, `include`, `set`, `temp`) | corner with model files and sections, corner variables, `temperature` |
| `.tran .ac .dc .op .noise` lines of the analysis code block | analyses with their options |
| `.options errpreset=conservative` | the tran analysis's `errpreset` |
| `.temp`, `.param`, `.include`, `.lib` | variables and test model files |
| `code … spectre` blocks | definition files |
| `output` (`v()`, `i()`, `at`, `re`/`im`, `x()`, `deriv`, `max`, `cross`, `settle`, `phase_margin`, `op("M1","gm")`, …) | outputs (`VS("/net")`, `IF("/V1/PLUS")`, `value`, `real`/`imag`, `xval`, `cross`, `settlingTime`, `phaseMargin`, `OP("/M1" "gm")`, …); attribute `analysis op` picks the dataset per output |
| `spec` `min`/`max` | spec `>`/`<` (bounds over bench vars folded to numbers) |
| core sources, passives, ammeters | their analogLib cells (`vdc`, `idc`, `cap`, `iprobe`, …; `--core-cells` keeps the `schemify_core` mirrors); `dc {VGS} ac 1` → `vdc` `VGS`, `acm` `1` |

Each bench also gets an OCEAN script, `ocean/<cell>.ocn` beside the `.sfyx`, that runs the same
setup headless and prints every output to `<cell>/<output>.txt` (one run per enabled corner,
under `<cell>/<corner>/`, when there are several; sweeps as `paramAnalysis`; an output with
`vs <other output>` is also printed as a `waveVsWave` plot):

```
SfyImport("/abs/ex.sfyx")                      ; in the CIW
cd ocean && ocean -nograph < dc_vgs.ocn         ; in a shell
```

Importing goes the other way. A comma list comes back as a `lin`/`log`/`values` sweep, and the
analyses come back as one code block named after the test. Monte Carlo and optimizer records
go back only into a view that came from Virtuoso, and anything without a maestro form stays on
the Schemify side; the report lists them.

### Different libraries for the same devices (`interop.map`)

When the Schemify library and the Virtuoso library name the same devices differently (an
xschem-imported sky130 against a Virtuoso sky130 kit), write `interop.map` at the project
root. It maps cell, pins and parameters, including value scaling, and a bench's model file
to the Spectre file Maestro reads (`model <file> virtuoso <spectre file>`, with `section <from> <to>` lines; any other model file that is not `.scs` is reported). Such instances are
re-mastered: their connections ride on labels, so no net changes even though the two symbols
differ in shape (spec §6.4, §8.2).

### First time with Virtuoso

The quickest check is the live test kit: run [`live/run.sh`](live/README.md) from your
Virtuoso project directory and read the verdict in `sfylive/out/report.md`. It does everything
below and more, in batch mode. To do it by hand instead:

The first session settles what this plugin could only guess about your Virtuoso release
(spec §13). Run these steps in order, in one Virtuoso session; every step writes a file, and
the files are what to send back.

**Before you start**

- Copy `schemify.il` and `sfy_probe.il` (written by `schemify-interop install-skill interop/`
  or the File menu item) to the machine that runs Virtuoso. `/tmp` below is on that machine.
- Create an empty library for scratch work in the Library Manager (`scratchLib` below; no
  technology needed, or attach the PDK's). It must be writable, not under design management
  (SOS/DesignSync), and never the library holding your designs.
- Close every schematic and ADE/maestro window of the cells you will use. An import refuses a
  cellview open for editing, and a maestro view open in a window keeps a lock.
- Open one schematic for editing and one maestro view by hand, then close them. That clears
  any "use next license level?" or PDK first-use dialog now, not halfway through a step. Answer
  "Always" if asked.

**Steps**

1. In the CIW: `load("/absolute/path/schemify.il")`, once per session (not also from
   `.cdsinit` this time). Check with `isCallable('SfySelfTest)`, which should print `t`.
2. `load("/absolute/path/sfy_probe.il")`, then
   `SfyProbe("scratchLib" ?pdkLib "yourPdk" ?pdkCell "nch")` (any PDK transistor; leave out
   the two keywords if there is no PDK). It writes `/tmp/sfy_probe.txt`, flushed section by
   section: the release, any function it lacks, and how it prints, orients, stores CDF data and
   answers the maestro calls. It touches only `scratchLib/sfy_probe` (a purged schematic and a
   saved maestro view). The `pdk` lines name your PDK's parameters: remove what you cannot
   share.
3. `SfySelfTest("myLib" "someCell" "scratchLib")`, once on a cell with PDK transistors and once
   on a testbench cell that has a maestro view. Each run dumps the cell, loads it into the
   scratch library, dumps it again and compares the two dumps. It prints `PASS` or the first
   lines that differ, and writes the same to `/tmp/sfy_selftest.txt`. The logs are
   `/tmp/sfy_selftest_a.sfyx.log` and `_b.sfyx.log`.
4. To try PDK callbacks, load that dump with callbacks on:
   `SfyImport("/tmp/sfy_selftest_a.sfyx" ?lib "scratchLib" ?overwrite t ?callbacks t)`, then
   look for `callback failed`, `clamped` and `derived` lines in its `.log`.

Every log starts with the Virtuoso version and the functions this release cannot call. It is
flushed line by line, so a run that stops on a dialog still leaves everything before it. The
CIW shows a `schemify: loading …` line before each cellview, so `CDS.log` shows where a run
stopped.

**Send back:** `/tmp/sfy_probe.txt`, `/tmp/sfy_selftest.txt`, `/tmp/sfy_selftest_*.sfyx` and
their `.log` files, every other `.sfyx.log` you produced, and `~/CDS.log`
(or the newest `CDS.log.N`).

## xschem

`schemify-interop xschem-export <project> top.shbench -o xs/` writes `xs/<lib>/<cell>.sym|.sch`
and an `xschemrc` fragment. Core devices land on xschem's own `devices/*.sym`, and cells first
imported from xschem point back at their original symbols while unedited (header `xfp`, the
fingerprint of the import); one edited in Schemify is written as its own cell, with a report
row. The test suite netlists the export
with a real xschem and compares it with Schemify's netlist.

The import runs in the editor (File ▸ **Import from xschem…**) or headless:

```
interop.xschem_import <lib-dir>... [--root <dir>]... [--xschemrc <file>]... [--models <file>[:<section>]]... --out <out-dir>

schemify cmd . interop.xschem_import '${XSCHEM_LIBRARY}/devices' '${ANALOG_ROOT}/design' \
    --root '${XSCHEM_LIBRARY}' \
    --xschemrc '${PDK_ROOT}/sky130A/libs.tech/xschem/xschemrc' --out imported
```

It is `schemify-interop xschem-import` (same job, same bytes out) without the command line's
host-only inputs (`--spiceinit --tech --cdf --no-core`) and its output check. Every `.sym` and
`.sch` under each `<lib-dir>` is converted; a `--root` only joins the search path, so the
symbols it holds must also be under a `<lib-dir>`. Paths are project-relative, or `${NAME}/…`
under a directory the plugin has the grant `read:<NAME>` for:

| Grant | Reads |
|---|---|
| `read_project` | project-relative paths |
| `read:ANALOG_ROOT` | `${ANALOG_ROOT}/…`: your design trees |
| `read:XSCHEM_LIBRARY` | `${XSCHEM_LIBRARY}/…`: xschem's own libraries (`devices/`) |
| `read:PDK_ROOT` | `${PDK_ROOT}/…`: a PDK's xschem library, `xschemrc` and model cards |
| `write_project` | the output directory, inside the project |

Any other variable works the same once granted. A path outside the project and every granted
root (an absolute path, `..`, or `${NAME}` without its grant) is refused by Schemify before
anything is read, and the plugin logs `interop: <path>: refused: outside the project and every granted read:<NAME> root`. Outputs land in `<out-dir>/<lib>/<cell>.<ext>`, with
`schemify.project` and `import-report.{md,txt}`.

## PDKs that stay on their host

A kit that may not leave its host is used from there. Schemify's PDK store serves its
devices by name from a scan (`pdk-scan`), `pdk-map` writes the rows that send those devices
to the kit's own Virtuoso cells, and `pdk-models` converts its models for your simulator on
the host. The [mirror](#bring-a-pdk-into-schemify-mirror) is the other way: a copy of the
symbols and CDF on your machine, for a kit you may copy.

### PDK scan

`schemify-interop pdk-scan` prints a PDK's device interface as Schemify cells, for
Schemify's PDK store to serve as a library without anything from the kit landing on disk. It
runs next to the kit (`ssh host schemify-interop pdk-scan --root /pdk/kit --entry
models/top.lib --dialect hspice --section tt`) and reads only under `--root`. Each top-level
`.subckt` becomes a cell with its ports in order; each MOS `.model` (bins collapsed) one with
`d g s b`. The cells have `format spice` and `format spectre` and parameter names only:
no defaults, bins or card values (a parameter is written only when an instance sets it).
Other model types are counted in an `issue` line. `--protocol` prints `pdkscan 1`.

Without the binary on the kit host, `pdk-scan --remote-script` prints a POSIX `sh` script
that frames only the structural lines of the files it is given (`.model name type`,
`.subckt` ports and parameter names, sections, includes). Pipe its output into a local
`pdk-scan --stdin --root <dir> --entry <file> …`: same cells, plus a `need <path>` line per
include to fetch next. The output format is in `src/pdk_scan.rs`.

Spectre kits (`--dialect spectre`) are read with a full Spectre reader:
every top-level `subckt` the entry reaches through `include` is a cell, names
in their own case, and top-level compact models (BSIM, PSP, HiSIM, UTSOI) get `d g s b`.
Lines it does not read are counted, never shown. Includes inside a corner `section`
are followed for the selected section.

### PDK map

`schemify-interop pdk-map --scan <dir> (--dump <cdfnames.sfyx> | --host <ssh name> --vlib <lib>...) [--lib <name>] -o interop.map`
writes the `interop.map` rows that send a scanned kit's cells to the kit's own Virtuoso
cells, so the rows come from the kit rather than from someone's notes. `<dir>` holds the
scanned `.shprim` cells of Schemify library `--lib` (default: the directory's name). The dump
is what `SfyCdfNames("<file>" list("<vlib>" ...))` writes in Virtuoso: for each cell of each
library, its base CDF's `model` default, its spectre simInfo `termOrder`, its CDF parameter
names and its symbol's terminal names. No values, no geometry.

A scanned cell `X` goes to the Virtuoso cell whose `model` default is `X` (ignoring case)
and whose `termOrder` has as many terminals as `X` has pins. Pins pair by position, and each
parameter name the two share becomes a `param` row. Ties go first to the cell whose symbol
has exactly the `termOrder` terminals (a symbol with its body pin beats one that inherits
it), then to the library named first, then to the cell name. `interop.report.md` (`.txt`)
beside the map gives each cell's choice and the reason for it (`mapped`) and says why each
other cell was not mapped (`needs_review:unmapped`: no candidate, or a pin-count mismatch).
The map passes `Mapping::parse` before it is written. It holds the kit's names, so keep it
out of public repositories, like a mirror.

After a remote scan refresh, one command makes the dump on the kit host and maps it
locally: `pdk-map --scan <cells> --host <ssh name> --vlib <vlib>... -o interop.map` runs `ssh <host> sh -s` (whatever the login shell) on a script that starts
Virtuoso in batch there on `SfyCdfNames` and prints only the dump. `pdk-map --remote-script --vlib <vlib>...` prints that script, for a caller that runs ssh itself and
passes the output to `--dump`. Nothing about the site is built in: the script takes these
variables from the environment `pdk-map` runs in:

| Variable | On the host |
|---|---|
| `SFY_CADENCE_ENV` | The site's or kit's Cadence setup script, sourced before Virtuoso starts: through `csh` (as `live/checks/run.sh` sources its `SFYCHECK_ENV`), or through `sh` when it ends in `.sh`. A relative path is relative to the login directory. |
| `VIRTUOSO` | The Virtuoso command, with arguments (default `virtuoso`, from the setup's `PATH`); the script adds `-nograph -restore <file> -log <file>`. |
| `CDS_LIC_FILE`, `CDS_LIC_ONLY` | Set after the setup script, so they win over it. Unset here: the setup's own. |
| `SFY_CDS_DIR` | The directory whose `cds.lib` defines the libraries, where Virtuoso runs (default the login directory). |
| `SFY_VIRTUOSO_TIMEOUT` | Seconds the session may take (default 1800). |

When Virtuoso cannot start (no command after the setup, an unreadable setup script, no
dump), the command fails with the reason and these variable names; the session log, if
any, stays on the host and only its path is printed. The script's temporary directory is
removed otherwise.

### PDK models

`schemify-interop pdk-models --root <dir> --entry <relpath>... --from <d> --to <d> -o <outdir>`
converts each model file a kit reaches into another dialect at the same relative path,
reporting losses by diagnostic code (`diag <relpath> <code> <count>`, never the
cards). The root must contain every file the kit includes (sky130: `--root sky130A`). A
`models <path>` line per entry names the converted file, absolute: what `set PDK_MODELS`
takes.

A dialect is named as the Schemify simulator that reads it (`ngspice`, `espice`, `xyce`,
`ltspice`, `spectre`; also `hspice`, `vacask`, and `spice` for ngspice), so `--to` takes the
simulator the project runs with.

A kit that must stay on its host is converted there. With `--host <ssh name>` the
`schemify-interop` on that host does the conversion (one ssh; `SFY_INTEROP` names the
command there when it is not on the login `PATH` or in `~/.local/bin`), `--root` and `-o`
are directories on the host, and only the report comes back:

```console
$ schemify-interop pdk-models --host pdkhost --root /proj/pdk/myPdk/models --entry top.scs \
      --from spectre --to ngspice -o /home/me/.cache/schemify/myPdk/ngspice
converted 41 file(s)
models /home/me/.cache/schemify/myPdk/ngspice/top.scs
end
```

Here the `models` lines are paths on the host, for a project whose runs go there (`host` in
its tech map). When the simulator reads the kit's own dialect nothing is copied and no ssh
runs: the `models` lines name the kit's files.

For a project whose kit `pdks.remote` names (a remote kit of Schemify's PDK store), one
command does this and writes the answer where Schemify reads it:

```
schemify-interop pdk-remote-models <project> --host <[user@]host> [--family <f>] [--to <simulator>] [-o <host dir>]
```

The kit's path, entry and dialect come from the record (`--family` picks one when there are
several). The simulator is `--to`, else the `simulator` row of the project's tech map. The
converted tree goes to `.cache/schemify/pdk-models/<family>/<simulator>` under the login
directory on the host (`-o` names another directory there), and the project's `set
PDK_MODELS` row becomes the converted entry's path; every other line of `schemify.project`
stays. A simulator that reads the kit's dialect gets the kit's own file. Run it again after
changing the simulator. `--host` must be the record's host, so a project file alone never
decides where ssh goes. Exit status: 0 written, 1 written and the conversion has notes, 2
nothing written and the manifest unchanged.

## What does not cross

Every conversion lists its losses in the report. The main ones are below; open gaps are
[issues](https://github.com/Scouren/Interoperate/issues).

- **Config views** (hierarchy editor) round-trip: their rules become the bench's `config`
  record, a Maestro test bound to one keeps that binding, and an unedited config goes back
  byte for byte. Lost after you edit one in Schemify: views with no Schemify impl, duplicate
  views and comments. Not carried at all: a config view on a cell that is not a bench,
  `prop.cfg`, and the library names inside the text when `SfyImport ?lib` renames a library.
- **Scripted instances.** An instance a script made with `dbCreateInst` holds none of the defaults its master's CDF
  stores on every instance (`storeDefault`). The loader places instances as the schematic
  editor does, so that one comes back with those defaults stored: the same values, more
  properties. An instance placed in the editor has them already and comes back unchanged.
- **Maestro setups** round-trip in full: the view's own setup rides in the bench, and a
  re-export updates the tests in place with only what you changed, instead of recreating
  them.
- **Monte Carlo and optimizer** setups map onto `montecarlo` and `optimize` records (samples,
  seed, sampling, nominal; algorithm, budget, goals from specs, var ranges as `vary`), and
  an edit goes back into the stored setup as only that change. They go back only into a
  view that came from Virtuoso: a bench made in Schemify has no setup to write them into,
  so they are reported. Reported, not sent: other algorithms, the optimizer's seed, config
  and corner. Monte Carlo draws do not match Spectre's sample by sample.
- **Several tests.** The default build imports a view's first test and reports the rest:
  Schemify's public format has no record for the others yet. With the `cadence-records`
  feature ([CONTRIBUTING.md](CONTRIBUTING.md)),
  a Maestro view of several tests becomes one bench with a `test` record per test: its own
  var values, enable, config, outputs and code; device parameters become `param` lines and
  `calcVal` becomes `result()` (runs refuse it for now). Lost: run plans, reliability,
  checks and asserts. A test's corner selection and design cell cross (`test corner`,
  `test design`). Kept only in the stored setup, not editable in Schemify, each a report
  row: spec weights, tolerances, `info` and minimize/maximize goals, per-corner spec
  overrides, an output's evaluation over corners, a test's own simulator, other maestro
  views of the cell. Disabled vars and outputs still export enabled.
- **Corners and analyses.** Maestro corner groups and a swept `temperature` keep their first point or model section;
  analysis forms map onto Spectre through ADE's own defaults (`hb` tones and `sens` are
  reported). Calculator functions without a Schemify form (`bandwidth`, `riseTime`, …) come
  back as commented outputs; `.ic`, `.nodeset` and `.meas` lines stay code.
- **ADE L states** (`SfyAdeLExport`, `SfyAdeLImport`) map onto the bench like a Maestro test:
  design, variables, temperature, analyses, model files and outputs (no corners or specs).
  An unedited bench gives the state back byte for byte; an edited one becomes a Maestro
  test, never an ADE L state (Interop writes no ADE L SKILL). A component it cannot read,
  such as the `convergence` archive, is kept and reported.
- **Maestro results.** The command refuses for now: it needs the design hash of Schemify's
  run, which Schemify's public interface does not offer yet. What it maps when it can:
  Maestro results (`SfyAdeResults`, then `schemify-interop maestro-results <project> <dump> <bench>`) become one imported Schemify run of the bench: each corner and design point is
  a job with its waveforms, values and spec verdicts, read exactly from the history's
  `.rdb`; a Monte Carlo history's points are its samples. Only the first test maps.
  Reported, not mapped: the other tests, values reduced across corners or sweeps, Monte
  Carlo statistics, and the `near` verdict (it comes across as `fail`). sp, stb, pss and
  noise totals, the operating point and pac's sidebands (one block each) come across;
  `dcOpInfo` device values need Schemify's ngspice name map and are reported; noise
  contributions and stb margins are skipped lines, and a pss harmonic axis is a plain sweep.
- **Layout views** cross as GDS (`SfyLayoutExport`, `schemify-interop layout-export`/
  `layout-import`, `SfyLayoutImport`): `<cell>.<view>.gds` beside the cell for KLayout,
  with a generated `.lyp`/`.lyt`. An unchanged GDS gives the OA view back byte for byte; an
  edited one is streamed in by `strmin` and the report lists KLayout's diff. Lost after an
  edit: PCell parameters, nets other than pins, cellview and shape properties, label font
  and height, vias (they come back as instances), blockages, rows, markers, groups,
  boundaries, constraints, and edits inside existing sub-cells. Extracted views become a
  `code` block.
- **CDF callbacks:** a design library's callbacks of the plain assignment form
  (`cdfgData->w->value = …` over numbers, params and arithmetic) cross as Schemify
  `computed` math. The rest stay Virtuoso's, each with its reason in the report, and so do a
  PDK's derived parameters (`ad`, `as`, finger widths): see "Derived parameters" above.
- **Redrawn cellviews.** On a cellview you redraw, every surviving object keeps how Virtuoso drew it (label fonts,
  justification, flags and offsets, bus widths, noConn names). What does not: a multi-point
  wire's segmentation (Virtuoso splits it into 2-point wires). Instance properties and
  textDisplays survive the redraw too.
- **Schematics:** what Virtuoso holds and Schemify has no record for is counted per kind
  (`skipped`): shapes, textDisplays, user properties, non-rectangular pin figures (as their
  box), unsaved edits. Not carried, each a row: multi-sheet designs (each sheet a pinless
  sub-cell, nets across sheets not joined), SKILL PCell symbols (the default variant),
  Constraint Manager constraints, a library's `libInit.il` and library CDF, OA views the
  dump leaves out, text views other than Verilog-A/Verilog, design management. Virtuoso's
  own connectivity rides in the dump, and any net the import draws differently is a row.
- **PDKs:** HSPICE-D and auLvs simInfo, `opParamExprList`, `termMapping` and netlist
  procedures stay Virtuoso's, one row per cell; an inherited connection that defaults to
  another one gets the inner default net; a cell past 256 parameters keeps the netlisted
  ones first.
- **xschem:** non-default corners, sweeps, outputs, specs, optimizer records, waivers. From
  xschem: graphs, images and launchers, Tcl, bus taps, parametric bus widths, per-element
  value lists (`?1 a,b,…`, kept for the way back to xschem), `lvs_ignore`, xschemrc
  netlister settings, CDL netlist text, module parameters and core devices in Verilog; each
  is a report row. A bench copy (`X__top`) exports as its own file and is not merged back.

## How this is tested without Virtuoso

No Cadence tool runs here, so:

- **The SKILL subset.** The SKILL is written in plain prefix form `(f a b)`, which Virtuoso
  reads everywhere. A test-only interpreter (`tests/skill/`) executes it exactly and refuses
  anything outside the subset: C-style calls, infix operators, scale-suffixed or zero-padded
  numbers.
- **The mock Virtuoso.** It implements every Cadence function the scripts call, with each
  call's arity and argument types checked. A lint fails on any call it does not know.
- **Both sides together** (`tests/virtuoso_e2e.rs`):
  - A Rust export loaded by the shipped SKILL, dumped by it, and imported by Rust is
    byte-identical.
  - A Virtuoso-made dump imported, exported and reloaded into the original library dumps
    identically.
- **The gm/Id solver** is written in both SKILL and Rust, and the two agree bit for bit on
  random vectors. The Rust one is within 2 % of an analytic device.
- **xschem export** is checked against real xschem netlists.
- **What cannot be proven here** is listed as numbered assumptions in spec §13. `SfySelfTest`
  and the probe settle them on the first real run.

## Development

```sh
nix develop                    # the pinned Rust 1.95.0, xschem, ngspice and wasmtime
cargo test --features cli      # every native test
./build.sh                     # rebuilds interop.wasm (reproducible; commit it with the change)
```

`SCHEMIFY_REQUIRE_XSCHEM=1 cargo test --features cli --test guest --test xschem_export` fails
instead of skipping when xschem is missing (the dev shell has it). Changes are listed in
[CHANGELOG.md](CHANGELOG.md).

[CONTRIBUTING.md](CONTRIBUTING.md) has the code map, how the tests get their oracles, the
optional `cadence-records` feature, CI, and the rules for parallel lanes.

The normative spec is `docs/spec/interop.md` in Schemify's repository (xschem import:
`import.md`), and the `§` numbers in this README are that spec's. It is not in the public
SDK yet; the plugin interface is ([plugin-abi.md](https://github.com/Scouren/Schemify-Plugins/blob/main/docs/spec/plugin-abi.md),
[config.md](https://github.com/Scouren/Schemify-Plugins/blob/main/docs/spec/config.md)).

## Support

Questions and bugs: [open an issue](https://github.com/Scouren/Interoperate/issues). Attach the conversion's report
(`<name>.report.md`) and, for a Virtuoso load, its `.sfyx.log`. They name cells and
parameters, so leave out anything from a PDK you may not share.

## License

MIT: see [LICENSE](LICENSE).
