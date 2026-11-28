use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use ol_platform_api::InstallerStart;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerAsked {
    pub installer: PathBuf,
    pub args: Vec<String>,
}

type During = Box<dyn Fn(&Path) + Send + Sync>;

// Starts nothing: each start is written down and answered as the test chose.
pub struct RecordingInstaller {
    starts: bool,
    during: Option<During>,
    asked: Mutex<Vec<InstallerAsked>>,
}

impl RecordingInstaller {
    pub fn new() -> Self {
        Self::answering(true)
    }

    // A start that Windows refused.
    pub fn refusing() -> Self {
        Self::answering(false)
    }

    fn answering(starts: bool) -> Self {
        Self {
            starts,
            during: None,
            asked: Mutex::default(),
        }
    }

    #[must_use]
    pub fn during_start(mut self, during: impl Fn(&Path) + Send + Sync + 'static) -> Self {
        self.during = Some(Box::new(during));
        self
    }

    pub fn asked(&self) -> Vec<InstallerAsked> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Default for RecordingInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl InstallerStart for RecordingInstaller {
    fn start(&self, installer: &Path, args: &[&str]) -> bool {
        if let Some(during) = &self.during {
            during(installer);
        }
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(InstallerAsked {
                installer: installer.to_path_buf(),
                args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            });
        self.starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_start_is_written_down_and_answered_as_chosen() {
        let started = RecordingInstaller::new();
        assert!(started.start(Path::new("setup.exe"), &["--updated", "/S"]));
        assert_eq!(
            started.asked(),
            [InstallerAsked {
                installer: PathBuf::from("setup.exe"),
                args: vec!["--updated".to_owned(), "/S".to_owned()],
            }]
        );

        let refused = RecordingInstaller::refusing();
        assert!(!refused.start(Path::new("setup.exe"), &[]));
        assert_eq!(refused.asked().len(), 1);
    }

    #[test]
    fn what_runs_during_a_start_sees_the_installer_before_the_start_answers() {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let during = std::sync::Arc::clone(&seen);
        let started = RecordingInstaller::refusing().during_start(move |installer| {
            during.lock().unwrap().push(installer.to_path_buf());
        });
        assert!(!started.start(Path::new("setup.exe"), &["/S"]));
        assert_eq!(*seen.lock().unwrap(), [PathBuf::from("setup.exe")]);
        assert_eq!(started.asked().len(), 1);
    }
}
