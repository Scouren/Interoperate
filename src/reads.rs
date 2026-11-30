//! The files a command opens, for Schemify's kit-learn report (feature `cli`). A command that
//! reads a PDK's models, a technology file or a Virtuoso kit file opens it through [`read`] or
//! [`read_to_string`]; when the environment variable [`ENV`] names a file, each one that opened
//! is appended to it as a line holding its absolute path. `schemify-interop plugin` sets it for
//! the command it runs and answers with the paths as `"reads"`. Without the variable these are
//! `std::fs::read` and `std::fs::read_to_string`.

use std::io::Write;
use std::path::Path;

/// The variable naming the file the opened paths are appended to.
pub const ENV: &str = "SFY_READS_FILE";

/// `std::fs::read`, noting `path` when it opened.
///
/// # Errors
///
/// Those of `std::fs::read`.
pub fn read(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    let bytes = std::fs::read(path.as_ref())?;
    note(path.as_ref());
    Ok(bytes)
}

/// `std::fs::read_to_string`, noting `path` when it opened.
///
/// # Errors
///
/// Those of `std::fs::read_to_string`.
pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    let text = std::fs::read_to_string(path.as_ref())?;
    note(path.as_ref());
    Ok(text)
}

/// Appends the absolute form of `path` to the file [`ENV`] names, if it names one.
fn note(path: &Path) {
    let Some(file) = std::env::var_os(ENV) else {
        return;
    };
    let Ok(abs) = std::path::absolute(path) else {
        return;
    };
    let Some(line) = abs.to_str().filter(|s| !s.contains('\n')) else {
        return;
    };
    // A failed note only leaves the path out of the report: the command's own work is unaffected.
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut f| writeln!(f, "{line}"));
}
