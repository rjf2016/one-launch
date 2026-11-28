use std::path::Path;

use ol_platform_api::{InstallerStart, ProcessArg, ProcessRunner};

use crate::processes::WindowsProcesses;

#[derive(Default)]
pub struct WindowsInstallerStart(WindowsProcesses);

impl WindowsInstallerStart {
    pub const fn new() -> Self {
        Self(WindowsProcesses::new())
    }
}

impl InstallerStart for WindowsInstallerStart {
    fn start(&self, installer: &Path, args: &[&str]) -> bool {
        let (Some(exe), Some(folder)) = (
            installer.to_str(),
            installer.parent().and_then(Path::to_str),
        ) else {
            return false;
        };
        let args: Vec<ProcessArg<'_>> = args.iter().map(|arg| ProcessArg::Plain(arg)).collect();
        self.0.start(exe, &args, folder).is_ok()
    }
}
