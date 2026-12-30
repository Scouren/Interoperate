-- Interoperate as Schemify has it: the program `schemify-interop`, which a release of Schemify holds
-- beside the app, speaks the child protocol as `schemify-interop plugin`.
---@type schemify.Plugin
return {
  name = "interop",
  module = "pyshim.wasm",
  child = { "schemify-interop", "plugin" },
  prefix = "interop",
  grants = {
    "spawn:schemify-interop", "read_project", "write_project", "network", "read:XSCHEM_LIBRARY",
    "read:PDK_ROOT", "read:HOME", "read:XDG_DATA_HOME", "read:XDG_CACHE_HOME",
    "read:SSL_CERT_FILE", "read:SSL_CERT_DIR", "read:HTTPS_PROXY", "read:SSH_AUTH_SOCK",
    "read:VIRTUOSO", "read:SFY_CADENCE_ENV", "read:CDS_LIC_FILE",
  },
}
