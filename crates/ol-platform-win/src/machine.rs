// This PC behind the ports, for the build that reaches the real launchers.

use std::path::PathBuf;
use std::sync::Arc;

use ol_platform_api::{LauncherFolders, Platform};
use thiserror::Error;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_ProgramData, FOLDERID_RoamingAppData,
};
use windows::core::GUID;

use crate::clock::SystemClock;
use crate::data_folder::known_folder;
use crate::files::WindowsFiles;
use crate::processes::WindowsProcesses;
use crate::registry::WindowsRegistry;
use crate::shell::WindowsShell;

pub fn platform() -> Platform {
    Platform {
        registry: Arc::new(WindowsRegistry),
        processes: Arc::new(WindowsProcesses::new()),
        files: Arc::new(WindowsFiles),
        shell: Arc::new(WindowsShell),
        clock: Arc::new(SystemClock),
    }
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("Windows did not name the {0} folder, so One Launch cannot find the launchers' files")]
pub struct FolderUnnamed(pub &'static str);

// From Windows itself, not from the environment, which any program that starts this one can set. A folder Windows does not name is not guessed: anyone on the PC can make C:\AppData.
pub fn launcher_folders() -> Result<LauncherFolders, FolderUnnamed> {
    launcher_folders_from(known_folder)
}

fn launcher_folders_from(
    named: impl Fn(&GUID) -> Option<PathBuf>,
) -> Result<LauncherFolders, FolderUnnamed> {
    let folder = |id: &GUID, word: &'static str| {
        named(id)
            .and_then(|folder| folder.into_os_string().into_string().ok())
            .ok_or(FolderUnnamed(word))
    };
    Ok(LauncherFolders {
        app_data: folder(&FOLDERID_RoamingAppData, "roaming AppData")?,
        local_app_data: folder(&FOLDERID_LocalAppData, "local AppData")?,
        program_data: folder(&FOLDERID_ProgramData, "ProgramData")?,
    })
}

// For the log, which masks the user's name and profile folder wherever they stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders {
    pub user_profile: Option<String>,
    pub user_name: Option<String>,
}

#[expect(
    clippy::disallowed_methods,
    reason = "the environment is read here, in ol-platform-win"
)]
fn variable(name: &str) -> Option<String> {
    std::env::var_os(name)
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.trim().is_empty())
}

pub fn folders() -> Folders {
    Folders {
        user_profile: variable("USERPROFILE"),
        user_name: variable("USERNAME"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the variables are the second opinion on which folders Windows means"
    )]
    fn windows_names_the_three_folders_the_launchers_keep_their_files_in() {
        let folders = launcher_folders().unwrap();
        for (folder, variable) in [
            (&folders.app_data, "APPDATA"),
            (&folders.local_app_data, "LOCALAPPDATA"),
            (&folders.program_data, "ProgramData"),
        ] {
            assert!(std::path::Path::new(folder).is_absolute(), "{variable}");
            let named = std::env::var(variable).unwrap();
            assert!(
                folder.eq_ignore_ascii_case(named.trim_end_matches('\\')),
                "not the folder %{variable}% names"
            );
        }
    }

    fn named(id: &GUID) -> Option<PathBuf> {
        [
            (FOLDERID_RoamingAppData, r"D:\Roaming"),
            (FOLDERID_LocalAppData, r"D:\Local"),
            (FOLDERID_ProgramData, r"D:\ProgramData"),
        ]
        .into_iter()
        .find(|(known, _)| known == id)
        .map(|(_, folder)| PathBuf::from(folder))
    }

    #[test]
    fn a_folder_windows_does_not_name_is_refused_and_named_and_none_is_guessed() {
        assert_eq!(
            launcher_folders_from(named),
            Ok(LauncherFolders {
                app_data: r"D:\Roaming".to_owned(),
                local_app_data: r"D:\Local".to_owned(),
                program_data: r"D:\ProgramData".to_owned(),
            })
        );
        for (missing, word) in [
            (FOLDERID_RoamingAppData, "roaming AppData"),
            (FOLDERID_LocalAppData, "local AppData"),
            (FOLDERID_ProgramData, "ProgramData"),
        ] {
            let refused = launcher_folders_from(|id| if *id == missing { None } else { named(id) })
                .unwrap_err();
            assert_eq!(refused, FolderUnnamed(word));
            assert_eq!(
                refused.to_string(),
                format!(
                    "Windows did not name the {word} folder, so One Launch cannot find the launchers' files"
                )
            );
        }
    }
}
