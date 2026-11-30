// What Start with Windows and the updater can do for this copy. Both need a per-user copy the installer put in place, running on the default data folder; a copy that has been told nothing is a development copy, and both say so.

use std::sync::atomic::{AtomicBool, Ordering};

use ol_formats::winpath;
use thiserror::Error;

use crate::win32;

// The key earlier versions' installer made, UUIDv5(appId, electron-builder's namespace), so an existing install is found.
pub const INSTALLER_GUID: &str = "37275e3e-77ba-54aa-bc32-31551d28dc0d";
pub const INSTALL_REGISTRY_KEY: &str = r"Software\37275e3e-77ba-54aa-bc32-31551d28dc0d";
pub const INSTALL_LOCATION_VALUE: &str = "InstallLocation";
pub const UNINSTALLER_NAME: &str = "Uninstall OneLaunch.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateUnavailable {
    Development,
    CustomDataFolder,
    NotInstalled,
    AllUsersInstall,
}

impl UpdateUnavailable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::CustomDataFolder => "custom-data-folder",
            Self::NotInstalled => "not-installed",
            Self::AllUsersInstall => "all-users-install",
        }
    }

    // The hint under the Version row.
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Development => "Updates work only in the installed app.",
            Self::CustomDataFolder => {
                "Updates are off while One Launch runs from a custom data folder."
            }
            Self::NotInstalled => {
                "Updates work only in a copy installed with the One Launch installer."
            }
            Self::AllUsersInstall => {
                "Updates need a per-user install. Reinstall and choose \"Only for me\"."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStep {
    Check,
    Download,
    Verify,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Unavailable(UpdateUnavailable),
    Idle,
    Checking,
    UpToDate { checked_at: String },
    Downloading { version: String, percent: u8 },
    Ready { version: String },
    Failed { step: UpdateStep, message: String },
}

impl UpdateStatus {
    // After the version in the Version row, "<version> · <this>".
    pub fn state_text(&self) -> String {
        match self {
            Self::Unavailable(_) => "Off for this copy".to_owned(),
            Self::Idle => "Not checked yet".to_owned(),
            Self::Checking => "Checking…".to_owned(),
            Self::UpToDate { .. } => "Up to date".to_owned(),
            Self::Downloading { version, percent } => format!("Downloading {version} · {percent}%"),
            Self::Ready { version } => format!("{version} is ready"),
            Self::Failed { step, .. } => match step {
                UpdateStep::Check => "Check failed",
                UpdateStep::Download => "Download failed",
                UpdateStep::Verify => "Not verified",
            }
            .to_owned(),
        }
    }

    // Whether "Check for updates" can be pressed.
    pub const fn can_check(&self) -> bool {
        !matches!(
            self,
            Self::Unavailable(_) | Self::Checking | Self::Downloading { .. }
        )
    }
}

// Start with Windows, as Settings shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutostartStatus {
    pub available: bool,
    pub open_at_login: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum AutostartError {
    #[error("Start with Windows is not available for this copy of One Launch")]
    Unavailable,
}

impl AutostartError {
    pub const fn code(self) -> &'static str {
        "UNAVAILABLE"
    }
}

// `Env` stands for an environment variable this app does not read; only recorded cases use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataDirSource {
    Default,
    Flag,
    Env,
}

// The installer's `InstallLocation` under the current user's key, as the registry gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallLocation {
    Found(String),
    Missing,
    Unreadable,
}

pub struct InstallInput<'a> {
    // Whether the app's build is the one the installer ships.
    pub installed_build: bool,
    pub data_dir_source: DataDirSource,
    pub exe_path: &'a str,
    pub file_exists: &'a dyn Fn(&str) -> bool,
    pub install_location: &'a dyn Fn() -> InstallLocation,
}

// Whether this is a per-user install's exe running on the default data folder. Each check is asked only once the ones before it passed.
pub fn per_user_install(input: &InstallInput<'_>) -> Result<(), UpdateUnavailable> {
    if !input.installed_build {
        return Err(UpdateUnavailable::Development);
    }
    if input.data_dir_source != DataDirSource::Default {
        return Err(UpdateUnavailable::CustomDataFolder);
    }
    let exe_dir = win32::dirname(input.exe_path);
    if !(input.file_exists)(&winpath::join(&[&exe_dir, UNINSTALLER_NAME])) {
        return Err(UpdateUnavailable::NotInstalled);
    }
    match (input.install_location)() {
        InstallLocation::Found(location)
            if !location.is_empty() && winpath::same_path(&location, &exe_dir) =>
        {
            Ok(())
        }
        _ => Err(UpdateUnavailable::AllUsersInstall),
    }
}

// A scripted release feed, the fake-launchers build's, lets any copy update without looking at the install.
pub fn update_availability(
    scripted_feed: bool,
    input: &InstallInput<'_>,
) -> Result<(), UpdateUnavailable> {
    if scripted_feed {
        return Ok(());
    }
    per_user_install(input)
}

// Only a per-user install has an uninstaller that removes this user's entry: a development run or a scratch data folder must never become the copy Windows starts.
pub fn login_item_available(input: &InstallInput<'_>) -> bool {
    per_user_install(input).is_ok()
}

// A copy that has been told nothing: the app hands what it worked out at start to the backend, and until then a copy is a development copy.
pub const fn this_copy() -> Result<(), UpdateUnavailable> {
    Err(UpdateUnavailable::Development)
}

pub const fn update_status() -> UpdateStatus {
    match this_copy() {
        Err(reason) => UpdateStatus::Unavailable(reason),
        Ok(()) => UpdateStatus::Idle,
    }
}

pub const fn autostart_status() -> AutostartStatus {
    autostart_status_of(this_copy())
}

// What a copy that is not asked shows: available or not, and off.
pub const fn autostart_status_of(copy: Result<(), UpdateUnavailable>) -> AutostartStatus {
    AutostartStatus {
        available: copy.is_ok(),
        open_at_login: false,
    }
}

// Without a login item handed in, no copy is one Windows may start at sign-in.
pub const fn set_autostart(_open_at_login: bool) -> Result<AutostartStatus, AutostartError> {
    Err(AutostartError::Unavailable)
}

static INSTALLED_BUILD: AtomicBool = AtomicBool::new(false);

// The installed build says so once, before the backend starts; nothing turns it back.
pub fn declare_installed_build() {
    INSTALLED_BUILD.store(true, Ordering::Relaxed);
}

// What the Build row and the log's `starting` line say.
pub fn build_label() -> &'static str {
    if INSTALLED_BUILD.load(Ordering::Relaxed) {
        "Packaged"
    } else {
        "Development"
    }
}

#[cfg(test)]
mod tests {
    use super::{build_label, declare_installed_build};

    // nextest runs each test in a process of its own, so the declaration reaches no other test.
    #[test]
    fn a_build_is_a_development_one_until_it_declares_itself_installed() {
        assert_eq!(build_label(), "Development");
        declare_installed_build();
        assert_eq!(build_label(), "Packaged");
        declare_installed_build();
        assert_eq!(build_label(), "Packaged");
    }
}
