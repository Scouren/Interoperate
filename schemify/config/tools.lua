---@type schemify.Tool[]
return {
  {
    name = "interop.virtuoso_export",
    group = "files",
    effect = "writes",
    provides = "pdk.export_virtuoso",
    fields = {
      { "bench", "str", required = true,
        [[The bench or cell file (project-relative, `.shbench` optional) to export, with
        everything it instantiates.]] },
      { "out", "str", required = true,
        "The `.sfyx` to write (project-relative); the report is `<out>.report.md` beside it." },
      { "project", "str",
        [[A library's own project directory (project-relative) the paths of this call are
        relative to.]] },
      { "core_cells", "int", min = 0, max = 1,
        "Keep the schemify_core mirror cells instead of analogLib masters. (1 = yes)" },
      { "libs", "str_list", "Library renames `SchemifyLib=VirtuosoLib`." },
    },
    doc = [[
      Export Schemify cells as one `.sfyx` for Cadence Virtuoso (a gm/Id-sized device goes out as
      an intent), with a report of what needs review. Nothing is sent anywhere: the file goes to
      the server by the person.]],
    example = [[{"bench":"tb_amp","out":"export/tb_amp.sfyx"}]],
  },
  {
    name = "interop.virtuoso_import",
    group = "files",
    effect = "writes",
    fields = {
      { "sfyx", "str", required = true, "The `.sfyx` dump to read (project-relative)." },
      { "project", "str",
        [[A library's own project directory (project-relative) the paths of this call are
        relative to.]] },
      { "analoglib", "int", min = 0, max = 1,
        "Re-master analogLib instances onto core cells. (1 = yes)" },
      { "libs", "str_list", "Library renames `VirtuosoLib=SchemifyLib`." },
    },
    doc = [[
      Import a Virtuoso `.sfyx` dump as Schemify cells, merging into existing files and keeping
      Schemify-only data. The report is `<sfyx>.report.md`.]],
    example = [[{"sfyx":"export/dump.sfyx"}]],
  },
  {
    name = "interop.install_skill",
    group = "files",
    effect = "writes",
    fields = {
      { "dir", "str", required = true,
        "The directory (project-relative) to write `schemify.il` and `sfy_probe.il` into." },
    },
    doc = [[
      Write the SKILL side of the Virtuoso bridge (`schemify.il`, `sfy_probe.il`) for the person to
      `load` in the CIW before `SfyImport`.]],
    example = [[{"dir":"export/skill"}]],
  },
  {
    name = "interop.xschem_export",
    group = "files",
    effect = "writes",
    provides = "pdk.export_xschem",
    fields = {
      { "cells", "str_list", required = true,
        "Cell files or directories (project-relative) to export." },
      { "out", "str", required = true,
        "The output directory (project-relative) for the `.sym` and `.sch` files." },
      { "project", "str",
        [[A library's own project directory (project-relative) the paths of this call are
        relative to.]] },
    },
    doc = [[
      Export Schemify cells as xschem symbols and schematics.]],
    example = [[{"cells":["lib"],"out":"export/xschem"}]],
  },
  {
    name = "interop.xschem_import",
    group = "files",
    effect = "writes",
    provides = "pdk.import_kit",
    fields = {
      { "libs", "str_list", required = true,
        "xschem library directories, in search order; every .sym/.sch under each is converted." },
      { "out", "str", required = true,
        "The output directory (project-relative) for the Schemify cells." },
      { "roots", "str_list",
        "Search-path directories (xschem's own libraries, a PDK's): what libs use of them is converted too." },
      { "models", "str_list", "Model files, `<file>[:<section>]`, for device limits." },
      { "xschemrc", "str_list", "xschemrc files (PDK path variables)." },
      { "no_core", "int", min = 0, max = 1, "Do not map devices onto the core library. (1 = yes)" },
    },
    doc = [[
      Bring an xschem design in as Schemify cells with an import report
      (`<out>/import-report.md`). Sizes are kept as written; re-solve them here.]],
    example = [[{"libs":["/ref/amp"],"out":"import/amp"}]],
  },
  {
    name = "pdk.fetch",
    group = "pdk",
    effect = "leaves",
    long = true,
    provides = "pdk.fetch",
    fields = {
      { "action", "str", "enable (default), fetch or ls-remote." },
      { "family", "str", required = true, "The ciel PDK family (sky130, gf180mcu, ihp-sg13)." },
      { "root", "str", "The PDK root to enable into (project-relative)." },
      { "libs", "str_list", "Libraries to install (ciel -l)." },
      { "version", "str", "The ciel version id." },
    },
    doc = [[
      Run ciel for a PDK family: list the versions (`ls-remote`), or download and enable one. The
      PDK store uses this; prefer `pdk.install`, which also imports the kit.]],
    example = [[{"action":"ls-remote","family":"sky130"}]],
  },
  {
    name = "pdk.remote_models",
    group = "pdk",
    effect = "leaves",
    long = true,
    provides = "pdk.remote_models",
    fields = {
      { "host", "str", required = true, "The ssh host of the remote kit (`pdks.remote`)." },
      { "family", "str", "The kit's family when the project has several remotes." },
      { "to", "str", "The simulator to convert the models for." },
      { "out", "str", "The output directory on the host." },
    },
    doc = [[
      Convert a remote kit's models on its host for the project's simulator and write the answer
      into the project's `set PDK_MODELS`. The kit stays on its host.]],
    example = [[{"host":"pdk@pdkhost","to":"ngspice"}]],
  },
  {
    name = "interop.virtuoso_pull",
    group = "files",
    effect = "leaves",
    long = true,
    fields = {
      { "host", "str", required = true,
        "The ssh host where Virtuoso runs (a name from the person's ssh config)." },
      { "vlib", "str", required = true, "The Virtuoso library to pull." },
      { "cells", "str_list", "Only these cells (default: every cell)." },
      { "refs", "str_list",
        "Other libraries whose masters travel with it (their symbols and CDF leave the host)." },
      { "pins", "int", min = 0, max = 1,
        [[Draw the masters of the libraries not in refs around their pins: only the names,
        directions and places of those leave the host (1 = yes).]] },
      { "no_maestro", "int", min = 0, max = 1, "Leave the maestro setups out (1 = yes)." },
      { "analoglib", "int", min = 0, max = 1,
        "Re-master analogLib instances onto core cells (1 = yes)." },
      { "libs", "str_list", "Library renames `VirtuosoLib=SchemifyLib`." },
    },
    doc = [[
      Pull a Virtuoso library over ssh and import it as Schemify cells: one ssh run, nothing
      installed on the host. The dump and its report stay under `.schemify/virtuoso/`.]],
    example = [[{"host":"pdkhost","vlib":"myLib"}]],
  },
  {
    name = "interop.virtuoso_push",
    group = "files",
    effect = "leaves",
    long = true,
    fields = {
      { "cells", "str_list", required = true,
        "Cell files or directories (project-relative) to send." },
      { "host", "str", required = true, "The ssh host where Virtuoso runs." },
      { "into", "str",
        "The Virtuoso library to load into (default: the libraries the records name)." },
      { "overwrite", "int", min = 0, max = 1, "Replace cellviews that exist (1 = yes)." },
      { "callbacks", "int", min = 0, max = 1, "Run the CDF callbacks while loading (1 = yes)." },
      { "core_cells", "int", min = 0, max = 1,
        "Keep the schemify_core mirror cells instead of analogLib masters (1 = yes)." },
      { "libs", "str_list", "Library renames `SchemifyLib=VirtuosoLib`." },
    },
    doc = [[
      Export cells and load them into Virtuoso on the host over ssh, then print the load's log.
      Without `overwrite`, an existing cellview is left alone and counted.]],
    example = [[{"cells":["tb_amp"],"host":"pdkhost","into":"scratchLib"}]],
  },
  {
    name = "pdk.models",
    group = "pdk",
    effect = "writes",
    provides = "pdk.models",
    fields = {
      { "root", "str", required = true, "The kit's root directory." },
      { "entries", "str_list", required = true, "Model files relative to the root." },
      { "from", "str", required = true, "The kit's dialect (spice, hspice, spectre, ...)." },
      { "to", "str", required = true,
        "The target dialect (ngspice, espice, xyce, ltspice, hspice, spectre, vacask)." },
      { "out", "str", required = true, "The output directory (project-relative)." },
    },
    doc = [[
      Convert a kit's model files to another simulator's dialect (exit 1 in the answer's `notes`:
      written with losses). The PDK store uses this for `pdk.export`.]],
    example = [[
      {"root":".schemify/pdks/sky130/v1/root","entries":["sky130A/libs.tech/combined/sky130.lib.spice"],"from":"spice","to":"xyce","out":".schemify/pdks/sky130/v1/export/xyce"}]],
  },
  {
    name = "pdk.scan",
    group = "pdk",
    effect = "writes",
    provides = "pdk.scan",
    fields = {
      { "action", "str", required = true,
        [[remote_script (the script the remote host runs) or scan (scan the frames in
        `stdin_file`).]] },
      { "out_file", "str", required = true,
        [[Where the output goes (project-relative); the answer's `status` is the scan's exit
        status.]] },
      { "stdin_file", "str", "scan: the frames to scan (project-relative)." },
      { "dialect", "str", "scan: the kit's dialect." },
      { "entry", "str", "scan: the kit's entry file on the host." },
      { "section", "str", "scan: the model section." },
      { "lib", "str", "scan: the library name." },
    },
    doc = [[
      The local half of a remote kit's scan: the script a host runs to read the kit, and the
      scan of the frames it sent back. The PDK store uses this for `pdk.remote.refresh`.]],
    example = [[{"action":"remote_script","out_file":".schemify/scan/script.sh"}]],
  },
}
