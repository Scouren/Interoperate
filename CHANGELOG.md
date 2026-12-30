# Changelog

All notable changes to interop are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Each version is tagged
`v<version>`; within a version, changes are summarized by the date of the commits.

## [Unreleased]

- Fixed: every command read a project's libraries from `schemify.project` alone. A project with
  today's `schemify.lua` had none, so an export of anything that uses a kit was refused, and an
  import wrote its libraries where Schemify does not look. Both files are read and edited now; in
  the Lua one only the rows that change (`src/cli/project.rs`).
- Fixed: a Virtuoso import took what ADE answers for form fields nobody set (`maxiters` 150,
  `annotate` status, ...) for settings, so every tran, dc, ac and noise analysis came back as
  Spectre code and no longer ran in a SPICE simulator (`forms.tsv` lacked the rows). The mock Virtuoso now answers those fields as the real one does.
- `xschem-import`: of a `--root` directory, the cells the converted files use are converted too.
  Before they were missing symbols, and a design had to be imported with the whole PDK.
- `xschem-import`: a symbol reference that leads nowhere (a path of its author's computer, a folder
  since renamed) is taken for the only file of its name, with a `needs_review:name` row.
- Fixed: `xschem-import` aborted when a directory was on the search path twice.
- Fixed: the texts of Virtuoso symbols and notes were five times too large in Schemify, and
  Schemify's five times too small in Virtuoso. Both now have the height they are drawn with.
- `virtuoso-import`: the comparison with Virtuoso's own nets covers a cell's pins, and devices
  `interop.map` binds to other pin names. A net such a device lost had no report row.
- Added: `virtuoso-pull --pins` and `SfyExport ?pins t`. Of a master that stays on the host the dump
  says where its pins are, and the import draws a device around them, which the wires meet.
- Fixed: a device `interop.map` binds to a cell with its pins elsewhere lost its nets on import. It
  is placed so that its pins land on the master's, as an analogLib device is; a pin that still
  misses is joined by labels.
- Added: `interop.virtuoso_pull` takes `pins`, the tool's form of `--pins`.
- Fixed: a Virtuoso import aborted on an instance property whose name has a space or another
  character no attribute can have, and wrote a file nothing reads for one called `at` or `name`.
  Both are kept with their type (`vprop`) and go back.
- Fixed: a Virtuoso import, and `layout-export`, aborted on a carriage return inside a line. It
  ends the line: where it was dropped before, the code after a `//` comment became part of it.
- Fixed: an xschem file of many nested `[` blocks overflowed the stack.
- Fixed: a NUL in a `.sfyx` string is refused; no SKILL string holds one, and it did not come back.
- Removed: the wasm guest (`interop.wasm`, `build.sh`, `wasm/schemify.project`). Schemify runs
  `schemify-interop plugin`. The program is now built for speed, not for a small module.

## 0.3.0 - 2026-11-30

- Fixed: the manifest used a removed form; it now starts `schemify-interop` through the app's
  shared container (the Zig SDK), and lists that permission. Correction: this alone does not make
  it install. Schemify builds before 2026-11-30 18:20 refuse a package that leaves `pyshim.wasm` to
  the app, so this release needs a later one.
- Added: a logo, shown in the store.

### 2026-11-29

- Every answer of `schemify-interop plugin` carries `"reads"`: the kit files the command opened
  (PDK models, technology, xschemrc and spiceinit files, Virtuoso dumps outside the project, an
  installed kit's cells under `.schemify/pdks/`), recorded through the new `reads` module via
  the `SFY_READS_FILE` variable. The project's own cells are not listed.
- The repository root is a Schemify package for the store: `schemify.project` is a process
  plugin (`schemify-interop plugin`, grants, `run_process` consent) and `tools.records` its tool
  rows (the agent's `interop.*` tools and the capabilities the PDK store asks for). The wasm
  guest's manifest moved to `wasm/schemify.project`.
- `schemify-interop plugin` also declares `interop.install_skill`, `interop.virtuoso_pull`,
  `interop.virtuoso_push` and the PDK store's local steps `pdk.models` (model conversion,
  exit 1 answered as `notes`) and `pdk.scan` (a remote kit's script and the scan of its frames,
  through `stdin_file` and `out_file`: the answer's `status` is the scan's own). The export tools
  take a `project` directory the other paths are relative to; every path written must stay
  inside the project.
- `schemify-interop plugin` speaks Schemify's process-plugin protocol over stdio (handshake with
  prefix `interop`; one job per line): the tools `interop.virtuoso_export`,
  `interop.virtuoso_import`, `interop.xschem_export` and `interop.xschem_import`, and the long
  jobs `pdk.fetch` (ciel `enable`, `fetch`, `ls-remote`, its steps streamed as progress) and
  `pdk.remote_models`. Each runs the matching subcommand as a child, so Schemify asks for them
  through its plugin host instead of spawning `schemify-interop ciel` itself.
- `schemify-interop ciel` rebuilds its private ciel environment when that environment no
  longer imports ciel (a system Python upgrade moves the interpreter its `python` points at),
  instead of failing with `ModuleNotFoundError: ciel`.

## [0.1.0] - 2026-11-15

### 2026-11-15

- Test fixtures copied from live Virtuoso sessions are hand-written now: the schematic gap
  dumps, the 256-parameter cap cell, a results point and a Monte Carlo history.
- The ADE analysis forms table (`src/virtuoso/ade/forms.tsv`) is hand-written and covers the
  common analyses: a field it does not list is kept as set, and reported when it is not a
  Spectre parameter.
- Comments name no product release, tool error code or vendor manual.

### 2026-11-14

- Store listing (`listing`) and this changelog.
- Test fixtures and comments carry no vendor documentation: the `cdfDump` reader's fixtures
  are synthetic, and the mock Virtuoso's signature tables are described as arity tables.
- `pdk-scan` and the README name no internal library: a Spectre kit's unread lines are "lines
  the Spectre reader does not read".

### 2026-11-11

- `virtuoso-pull` and `virtuoso-push`: one ssh connection each way and nothing installed on
  the Virtuoso host. `--ref` adds a library to analogLib and basic instead of replacing them.
- `pdk-remote-models`: a remote kit's models for the project's simulator, written into the
  project's `set PDK_MODELS`.
- `pdk-models`: a dialect is named as the Schemify simulator that reads it; the report names
  each converted entry (`models <absolute path>`).
- Maestro: Monte Carlo samples are job keys, `dcOpInfo` and pac families reach the raw file;
  a swept variable stored as `start:step:stop` goes back in that form; a spec with a bound is
  an optimizer goal only in the `cadence-records` format.
- `pdk-map`: each cell's spectre `propMapping` is dumped, so a parameter the CDF holds under
  another name still pairs.
- `live/host.sh`: one local entry point for the Virtuoso host (sync, build, kit, check).
  Checks that need a site's PDK stay in `live/local/`, untracked.
- README rewritten: what and why first, a quick start, requirements, a command table; the code
  map, development notes and lane rules moved to CONTRIBUTING.md.

### 2026-11-06 to 2026-11-07

- Builds on Schemify's public SDK only (`schemify-format`, `schemify-abi`,
  `schemify-plugin` from Scouren/Schemify-Plugins, pinned to `39da966`).
- Every URL points at the Scouren organization.

### 2026-11-04

- Cadence work in parallel lanes, each with a live check on a real Virtuoso:
  - Cosmetics: every object that survives a redraw keeps how Virtuoso drew it.
  - Maestro setups round-trip in full (setup XML, `active.state`, `maestro.sdb`), a view of
    several tests maps onto test records, and Monte Carlo and optimizer setups map onto
    `montecarlo` and `optimize` records.
  - Config views: `expand.cfg` rules map onto bench config records and back.
  - ADE L states map onto the bench like a Maestro test.
  - Maestro histories become one imported Schemify run (the `maestro-results` command).
  - Layout views cross as GDS through KLayout (`layout-export`, `layout-import`).
  - Design-library CDF callbacks of the plain assignment form become `computed` parameters.
  - Analyses cross as the Spectre statements ADE netlists.
- `pdk-map`: `interop.map` rows from a kit's scanned cells and a dump of its Virtuoso
  libraries, made locally or on the kit host over ssh.
- `pdk-models`: a kit's model files converted from one simulator dialect to another, losses
  reported by diagnostic code.
- xschem import from the plugin (`interop.xschem_import`) as well as the command line;
  schematic drawings, Verilog text and a file fingerprint cross; more xschem settings become
  report rows.
- Virtuoso import uses Virtuoso's own connectivity as the oracle: every net the import draws
  differently is a report row.
- `ciel`: runs ciel from `PATH`, else a private copy pinned to 3.2.0.
- The guest's size budget grew to 2304 KB as the lanes landed.

### 2026-11-02 to 2026-11-03

- `pdk-scan`: a PDK's device interface as Schemify cells, never card data; Spectre kits,
  corner sections and Verilog-A modules are read; unread lines are counted, never shown.
- Derived parameters: discovered, cached and refreshed from Virtuoso, without rule fitting.
- xschem export round trip through real xschem over the corpus.
- An export's directory argument names every cell file under it.

### 2026-10-18 to 2026-10-29

- A standalone repository: its own workspace, the Schemify crates pinned by git revision, the
  fixtures and corpus tooling copied in.
- Reproducible `build.sh` for `interop.wasm`, a Nix flake (the `schemify-interop` package and
  a dev shell), CI, nightly and release workflows, and the `schemify.project` manifest.

### 2026-10-15

- Fixes from a series of live Virtuoso runs: symbols, labels, arcs, net
  expressions, inherited nets, Maestro corners, specs, models and outputs.
- A live Virtuoso test kit (`live/`).
- `SfyCharacterize` measures what a device's CDF callbacks derive; gm/Id retargeting was
  removed (PDKs cross by translation).

### 2026-10-12

- First version, moved out of Schemify's core as a plugin: xschem import, Schemify → xschem
  export, the Virtuoso bridge (the SKILL dumper and loader, cell export and import, the
  `.sfyx` exchange file, `interop.map`), Maestro ⇄ bench mapping, the test-only SKILL
  interpreter and mock Virtuoso, fuzz targets, and the wasm guest.
