use std::path::Path;

use ol_platform_api::{
    Hive, LOGIN_ITEM_NAME, LoginItem, LoginItemError, RegistryReader, RegistryWriter,
};
use thiserror::Error;

use crate::processes::full_path;
use crate::registry::WindowsRegistry;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const START_HIDDEN_FLAG: &str = "--start-hidden";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ExeRefused {
    #[error("the path of One Launch holds a double quote")]
    Quote,
    #[error("the path of One Launch is not a full path")]
    NotFullPath,
}

#[derive(Clone, Debug)]
pub struct WindowsLoginItem {
    exe: String,
    run_key: String,
    approved_key: String,
}

impl WindowsLoginItem {
    pub fn new(exe: &Path, run_key: &str, approved_key: &str) -> Result<Self, ExeRefused> {
        let exe = exe.to_str().ok_or(ExeRefused::NotFullPath)?;
        if exe.contains('"') {
            return Err(ExeRefused::Quote);
        }
        if exe.contains('\0') || !full_path(exe) {
            return Err(ExeRefused::NotFullPath);
        }
        Ok(Self {
            exe: exe.to_owned(),
            run_key: run_key.to_owned(),
            approved_key: approved_key.to_owned(),
        })
    }

    pub fn for_this_user(exe: &Path) -> Result<Self, ExeRefused> {
        Self::new(exe, RUN_KEY, STARTUP_APPROVED_KEY)
    }

    // The installer keeps the value only when it begins with the exe in quotes.
    fn run_text(&self) -> String {
        format!("\"{}\" {START_HIDDEN_FLAG}", self.exe)
    }

    fn names_this_exe(&self, text: &str) -> bool {
        let program = match text.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or(quoted),
            None => text.split(' ').next().unwrap_or(text),
        };
        let fold = |path: &str| path.to_lowercase().replace('/', "\\");
        fold(program) == fold(&self.exe)
    }
}

// Windows writes 02 or 06 first for an entry that is on, 03 or 07 for one switched off in Task Manager.
fn switched_off(digits: &str) -> bool {
    digits
        .get(..2)
        .and_then(|first| u8::from_str_radix(first, 16).ok())
        .is_some_and(|first| first & 1 == 1)
}

impl LoginItem for WindowsLoginItem {
    fn starts_at_login(&self) -> Result<bool, LoginItemError> {
        let run = WindowsRegistry
            .get_string(Hive::Hkcu, &self.run_key, LOGIN_ITEM_NAME)
            .map_err(|_| LoginItemError::Read)?;
        if !run.is_some_and(|text| self.names_this_exe(&text)) {
            return Ok(false);
        }
        let approved = WindowsRegistry
            .get_binary(Hive::Hkcu, &self.approved_key, LOGIN_ITEM_NAME)
            .map_err(|_| LoginItemError::Read)?;
        Ok(!approved.is_some_and(|digits| switched_off(&digits)))
    }

    fn set(&self, on: bool) -> Result<(), LoginItemError> {
        if on {
            WindowsRegistry
                .set_string(Hive::Hkcu, &self.run_key, LOGIN_ITEM_NAME, &self.run_text())
                .map_err(|_| LoginItemError::Write)?;
        } else {
            WindowsRegistry
                .delete_value(Hive::Hkcu, &self.run_key, LOGIN_ITEM_NAME)
                .map_err(|_| LoginItemError::Write)?;
        }
        WindowsRegistry
            .delete_value(Hive::Hkcu, &self.approved_key, LOGIN_ITEM_NAME)
            .map_err(|_| LoginItemError::Write)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_keys_and_the_value_text_are_the_ones_windows_and_the_installer_read() {
        assert_eq!(RUN_KEY, r"Software\Microsoft\Windows\CurrentVersion\Run");
        assert_eq!(
            STARTUP_APPROVED_KEY,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
        );
        let exe = r"C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe";
        let item = WindowsLoginItem::for_this_user(Path::new(exe)).unwrap();
        assert_eq!(
            (item.run_key.as_str(), item.approved_key.as_str()),
            (RUN_KEY, STARTUP_APPROVED_KEY)
        );
        assert_eq!(
            item.run_text(),
            r#""C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe" --start-hidden"#
        );
    }

    #[test]
    fn the_installer_keeps_the_value_because_it_begins_with_the_quoted_exe() {
        let exe = r"C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe";
        let item = WindowsLoginItem::for_this_user(Path::new(exe)).unwrap();
        let installer_sees = format!("\"{}\"", exe.to_uppercase());
        let text = item.run_text();
        let start = text.get(..installer_sees.len()).unwrap_or_default();
        assert!(start.eq_ignore_ascii_case(&installer_sees));
    }

    #[test]
    fn only_an_odd_first_byte_is_switched_off() {
        for (digits, off) in [
            ("02", false),
            ("06000000", false),
            ("03", true),
            ("07000000", true),
            ("0f", true),
            ("", false),
            ("0", false),
        ] {
            assert_eq!(switched_off(digits), off, "{digits}");
        }
    }
}
