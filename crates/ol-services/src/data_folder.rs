use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use ol_model::SettingKey;
use ol_store::{
    BACKUPS_TO_KEEP, MigrationReport, Store, StoreError, database_backups_dir, database_path,
};
use ol_vault::local_state_path;
use thiserror::Error;
use time::OffsetDateTime;

use crate::updates::manifest::open_held;

const FOLDERS: [&str; 3] = ["artwork", "backups", "logs"];
const DATABASE: &str = "onelaunch.db";
const WAL: &str = "onelaunch.db-wal";
const SHM: &str = "onelaunch.db-shm";
const LOCAL_STATE: &str = "Local State";

#[derive(Debug, Error)]
pub enum OpenError {
    #[error(
        "The data folder could not be made ({0}). Check that its drive is there and that the folder can be written to."
    )]
    Folder(std::io::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl OpenError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Folder(_) => "INTERNAL",
            Self::Store(error) => error.code(),
        }
    }
}

pub fn open(data_dir: &Path, version: &str) -> Result<(Store, MigrationReport), OpenError> {
    fs::create_dir_all(data_dir).map_err(OpenError::Folder)?;
    for folder in FOLDERS {
        fs::create_dir_all(data_dir.join(folder)).map_err(OpenError::Folder)?;
    }
    let (store, migrated) = Store::open(&database_path(data_dir))?;
    // A database made by this start has nothing to announce, so its version counts as seen.
    if migrated.from == 0 && store.setting(SettingKey::WhatsNewLastSeen)?.is_none() {
        store.set_setting(SettingKey::WhatsNewLastSeen, version)?;
    }
    Ok((store, migrated))
}

// The folders Settings opens in Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Data,
    Logs,
    Backups,
}

impl Folder {
    pub fn path(self, data_dir: &Path) -> PathBuf {
        match self {
            Self::Data => data_dir.to_path_buf(),
            Self::Logs => data_dir.join("logs"),
            Self::Backups => data_dir.join("backups"),
        }
    }
}

pub fn back_up(store: &Store, data_dir: &Path) -> Result<PathBuf, StoreError> {
    store.backup(
        &database_backups_dir(data_dir),
        BACKUPS_TO_KEEP,
        OffsetDateTime::now_utc(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Earlier,
    Now(usize),
}

#[derive(Debug, Error)]
#[error("the files of the earlier copy could not be kept ({0})")]
pub struct KeepError(#[from] io::Error);

pub fn rollback_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups").join("takeover")
}

// The folder is the mark that the copy was made, so a later start never copies what this build wrote.
pub fn keep_for_rollback(data_dir: &Path) -> Result<Kept, KeepError> {
    let folder = rollback_dir(data_dir);
    match fs::symlink_metadata(&folder) {
        Ok(_) => return Ok(Kept::Earlier),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let database = database_path(data_dir);
    let has_database = match fs::symlink_metadata(&database) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    fs::create_dir_all(data_dir.join("backups"))?;
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(Kept::Earlier),
        Err(error) => return Err(error.into()),
    }
    if !has_database {
        return Ok(Kept::Now(0));
    }
    let key = local_state_path(data_dir);
    let mut sources = vec![
        (database.clone(), DATABASE),
        (database.with_file_name(WAL), WAL),
        (database.with_file_name(SHM), SHM),
    ];
    if key.parent().is_some_and(is_plain_folder) {
        sources.push((key, LOCAL_STATE));
    }
    copy_into(&folder, &sources)
        .map(Kept::Now)
        .map_err(|error| {
            let _ = fs::remove_dir_all(&folder);
            error.into()
        })
}

fn copy_into(folder: &Path, sources: &[(PathBuf, &str)]) -> io::Result<usize> {
    let mut copied = 0;
    for (source, name) in sources {
        if !fs::symlink_metadata(source).is_ok_and(|metadata| metadata.is_file()) {
            continue;
        }
        let mut from = open_held(source)?;
        let partial = folder.join(format!("{name}.partial"));
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        io::copy(&mut from, &mut to)?;
        to.sync_all()?;
        drop(to);
        fs::rename(&partial, folder.join(name))?;
        copied += 1;
    }
    Ok(copied)
}

fn is_plain_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}
