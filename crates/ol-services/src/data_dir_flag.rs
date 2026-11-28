// `--data-dir=<absolute folder>` as the Electron app reads it: every file of the run is kept in that folder, and a run with it is not the installed copy for updates or Start with Windows.

use ol_formats::{js, winpath};
use thiserror::Error;

use crate::win32;

pub const DATA_DIR_FLAG: &str = "--data-dir=";

// A flag that names nothing usable is refused instead of ignored: a run that asked for a scratch folder must never end up in the real one.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum DataDirFlagError {
    #[error("--data-dir= was given more than once with different folders")]
    MoreThanOnce,
    #[error("--data-dir= needs an absolute folder path, got \"{0}\"")]
    NotAbsolute(String),
    #[error("--data-dir= must name a folder, not the drive \"{0}\"")]
    Drive(String),
}

// The folder the flag names, or None without the flag.
pub fn data_dir_from_args<S: AsRef<str>>(args: &[S]) -> Result<Option<String>, DataDirFlagError> {
    let values: Vec<&str> = args
        .iter()
        .filter_map(|arg| arg.as_ref().strip_prefix(DATA_DIR_FLAG))
        .map(js::trim)
        .collect();
    let Some(&value) = values.first() else {
        return Ok(None);
    };
    if values.iter().any(|other| *other != value) {
        return Err(DataDirFlagError::MoreThanOnce);
    }
    if !winpath::is_absolute(value) {
        return Err(DataDirFlagError::NotAbsolute(value.to_owned()));
    }
    let folder = winpath::normalize(value);
    if win32::is_root(&folder) {
        return Err(DataDirFlagError::Drive(folder));
    }
    Ok(Some(folder.trim_end_matches('\\').to_owned()))
}
