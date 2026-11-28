// Start with Windows on two subkeys of a scratch key under HKCU\Software\OneLaunchRsTest that each test makes and deletes, whatever happens. The real Run and StartupApproved keys are never opened.

use std::path::Path;

use ol_platform_api::{
    Hive, LOGIN_ITEM_NAME, LoginItem, LoginItemError, RegistryReader, RegistryWriter,
};
use ol_platform_win::login_item::{ExeRefused, WindowsLoginItem};
use ol_platform_win::registry::WindowsRegistry;
use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_WOW64_64KEY, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegDeleteKeyExW, RegDeleteTreeW, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR};

const PARENT: &str = r"Software\OneLaunchRsTest";
const EXE: &str = r"C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe";
const RUN_TEXT: &str =
    r#""C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe" --start-hidden"#;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct ScratchKey(String);

impl ScratchKey {
    fn new() -> Self {
        Self(format!(r"{PARENT}\{}", uuid::Uuid::new_v4().simple()))
    }

    fn run(&self) -> String {
        format!(r"{}\Run", self.0)
    }

    fn approved(&self) -> String {
        format!(r"{}\StartupApproved", self.0)
    }

    fn item(&self, exe: &str) -> WindowsLoginItem {
        WindowsLoginItem::new(Path::new(exe), &self.run(), &self.approved()).unwrap()
    }
}

impl Drop for ScratchKey {
    fn drop(&mut self) {
        let key = wide(&self.0);
        let parent = wide(PARENT);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
            let _ = RegDeleteKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                KEY_WOW64_64KEY.0,
                None,
            );
            // Fails while another test still has a key under it, which then removes it.
            let _ = RegDeleteKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(parent.as_ptr()),
                KEY_WOW64_64KEY.0,
                None,
            );
        }
    }
}

struct Opened(HKEY);

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open(key: &str) -> Option<Opened> {
    let name = wide(key);
    let mut opened = HKEY::default();
    let code = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(name.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS | KEY_WOW64_64KEY,
            &raw mut opened,
        )
    };
    code.is_ok().then_some(Opened(opened))
}

fn subkeys(key: &str) -> Vec<String> {
    let Some(opened) = open(key) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for index in 0.. {
        let mut name = vec![0_u16; 256];
        let mut length = name.len() as u32;
        let code = unsafe {
            RegEnumKeyExW(
                opened.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut length,
                None,
                None,
                None,
                None,
            )
        };
        if code == ERROR_NO_MORE_ITEMS {
            break;
        }
        assert!(code.is_ok());
        found.push(String::from_utf16(&name[..length as usize]).unwrap());
    }
    found.sort();
    found
}

fn raw(key: &str, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    let opened = open(key)?;
    let name = wide(name);
    let mut bytes = vec![0_u8; 4096];
    let mut length = bytes.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let code = unsafe {
        RegQueryValueExW(
            opened.0,
            PCWSTR(name.as_ptr()),
            None,
            Some(&raw mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&raw mut length),
        )
    };
    code.is_ok().then(|| {
        bytes.truncate(length as usize);
        (kind, bytes)
    })
}

fn text_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn names(key: &str) -> Vec<String> {
    WindowsRegistry
        .list_values(Hive::Hkcu, key)
        .unwrap()
        .into_iter()
        .map(|value| value.name)
        .collect()
}

fn put_run(scratch: &ScratchKey, text: &str) {
    WindowsRegistry
        .set_string(Hive::Hkcu, &scratch.run(), LOGIN_ITEM_NAME, text)
        .unwrap();
}

fn put_approved(scratch: &ScratchKey, hex: &str) {
    WindowsRegistry
        .set_binary(Hive::Hkcu, &scratch.approved(), LOGIN_ITEM_NAME, hex)
        .unwrap();
}

#[test]
fn on_off_and_on_again_write_the_quoted_exe_and_the_flag_under_the_name_the_uninstaller_deletes() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    assert_eq!(LOGIN_ITEM_NAME, "OneLaunch");
    assert!(!item.starts_at_login().unwrap());

    for _ in 0..2 {
        item.set(true).unwrap();
        assert_eq!(
            raw(&scratch.run(), "OneLaunch"),
            Some((REG_SZ, text_bytes(RUN_TEXT)))
        );
        assert!(item.starts_at_login().unwrap());
        assert_eq!(subkeys(&scratch.0), ["Run"]);
        assert_eq!(names(&scratch.0), Vec::<String>::new());
        assert_eq!(names(&scratch.run()), ["OneLaunch"]);

        item.set(false).unwrap();
        assert_eq!(raw(&scratch.run(), "OneLaunch"), None);
        assert!(!item.starts_at_login().unwrap());
        assert_eq!(names(&scratch.run()), Vec::<String>::new());
        assert_eq!(names(&scratch.approved()), Vec::<String>::new());
    }
}

#[test]
fn a_value_for_another_exe_reads_as_off_and_on_replaces_it() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    for other in [
        r#""C:\Users\someone\AppData\Local\Programs\One Launch\Other.exe" --start-hidden"#,
        r#""C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe.bak""#,
        r#""C:\Program Files\One Launch\OneLaunch.exe" --start-hidden"#,
        r#"C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe --start-hidden"#,
        r#" "C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe""#,
        "",
    ] {
        put_run(&scratch, other);
        assert!(!item.starts_at_login().unwrap(), "{other}");
    }
    item.set(true).unwrap();
    assert_eq!(
        raw(&scratch.run(), "OneLaunch"),
        Some((REG_SZ, text_bytes(RUN_TEXT)))
    );
    assert!(item.starts_at_login().unwrap());
}

#[test]
fn this_exe_with_other_arguments_in_another_case_or_with_forward_slashes_reads_as_on() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    for same in [
        RUN_TEXT,
        r#""C:\Users\someone\AppData\Local\Programs\One Launch\OneLaunch.exe""#,
        r#""c:\users\SOMEONE\appdata\local\programs\one launch\onelaunch.EXE" --other "x y""#,
        r#""C:/Users/someone/AppData/Local/Programs/One Launch/OneLaunch.exe" --start-hidden"#,
    ] {
        put_run(&scratch, same);
        assert!(item.starts_at_login().unwrap(), "{same}");
    }

    let plain = r"D:\Games\OneLaunch\OneLaunch.exe";
    let item = scratch.item(plain);
    for same in [
        r"D:\Games\OneLaunch\OneLaunch.exe",
        r"d:\games\onelaunch\ONELAUNCH.exe --start-hidden",
        r#""D:\Games\OneLaunch\OneLaunch.exe" --start-hidden"#,
    ] {
        put_run(&scratch, same);
        assert!(item.starts_at_login().unwrap(), "{same}");
    }
    put_run(&scratch, r"D:\Games\OneLaunch\OneLaunch.exe2");
    assert!(!item.starts_at_login().unwrap());
}

#[test]
fn an_entry_switched_off_in_task_manager_reads_as_off_and_on_switches_it_on_again() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    put_run(&scratch, RUN_TEXT);
    for on in [
        "020000000000000000000000",
        "060000000000000000000000",
        "02",
        "",
    ] {
        put_approved(&scratch, on);
        assert!(item.starts_at_login().unwrap(), "{on}");
    }
    for off in ["030000000000000000000000", "070000000000000000000000", "FF"] {
        put_approved(&scratch, off);
        assert!(!item.starts_at_login().unwrap(), "{off}");
    }

    item.set(true).unwrap();
    assert_eq!(names(&scratch.approved()), Vec::<String>::new());
    assert!(item.starts_at_login().unwrap());
    assert_eq!(subkeys(&scratch.0), ["Run", "StartupApproved"]);
    assert_eq!(names(&scratch.run()), ["OneLaunch"]);

    put_approved(&scratch, "030000000000000000000000");
    item.set(false).unwrap();
    assert_eq!(names(&scratch.run()), Vec::<String>::new());
    assert_eq!(names(&scratch.approved()), Vec::<String>::new());
}

#[test]
fn a_value_of_another_kind_reads_as_not_this_exe_and_not_switched_off() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    WindowsRegistry
        .set_dword(Hive::Hkcu, &scratch.run(), LOGIN_ITEM_NAME, 1)
        .unwrap();
    assert!(!item.starts_at_login().unwrap());
    WindowsRegistry
        .set_binary(Hive::Hkcu, &scratch.run(), LOGIN_ITEM_NAME, "2200")
        .unwrap();
    assert!(!item.starts_at_login().unwrap());

    put_run(&scratch, RUN_TEXT);
    WindowsRegistry
        .set_dword(Hive::Hkcu, &scratch.approved(), LOGIN_ITEM_NAME, 3)
        .unwrap();
    assert!(item.starts_at_login().unwrap());
    WindowsRegistry
        .set_string(Hive::Hkcu, &scratch.approved(), LOGIN_ITEM_NAME, "03")
        .unwrap();
    assert!(item.starts_at_login().unwrap());
}

#[test]
fn off_with_nothing_there_succeeds_and_leaves_nothing_behind() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    item.set(false).unwrap();
    assert!(!item.starts_at_login().unwrap());
    assert_eq!(subkeys(&scratch.0), Vec::<String>::new());

    put_run(&scratch, RUN_TEXT);
    item.set(false).unwrap();
    item.set(false).unwrap();
    assert_eq!(names(&scratch.run()), Vec::<String>::new());
    assert_eq!(subkeys(&scratch.0), ["Run"]);
}

#[test]
fn only_the_value_of_its_own_name_is_touched() {
    let scratch = ScratchKey::new();
    let item = scratch.item(EXE);
    WindowsRegistry
        .set_string(Hive::Hkcu, &scratch.run(), "SomethingElse", RUN_TEXT)
        .unwrap();
    WindowsRegistry
        .set_binary(Hive::Hkcu, &scratch.approved(), "SomethingElse", "03")
        .unwrap();
    assert!(!item.starts_at_login().unwrap());
    item.set(true).unwrap();
    item.set(false).unwrap();
    assert_eq!(names(&scratch.run()), ["SomethingElse"]);
    assert_eq!(names(&scratch.approved()), ["SomethingElse"]);
    assert_eq!(
        raw(&scratch.run(), "SomethingElse"),
        Some((REG_SZ, text_bytes(RUN_TEXT)))
    );
}

#[test]
fn a_failure_says_fixed_words_and_nothing_of_the_path() {
    let scratch = ScratchKey::new();
    let item = WindowsLoginItem::new(
        Path::new(EXE),
        &format!("{}\0Run", scratch.0),
        &scratch.approved(),
    )
    .unwrap();
    let read = item.starts_at_login().unwrap_err();
    assert_eq!(read, LoginItemError::Read);
    let wrote = item.set(true).unwrap_err();
    assert_eq!(wrote, LoginItemError::Write);
    assert_eq!(item.set(false).unwrap_err(), LoginItemError::Write);
    for shown in [read.to_string(), wrote.to_string()] {
        assert!(!shown.contains("someone") && !shown.contains("OneLaunchRsTest"));
    }
    assert_eq!(subkeys(&scratch.0), Vec::<String>::new());
}

#[test]
fn an_exe_path_with_a_quote_or_that_is_not_full_is_refused() {
    let scratch = ScratchKey::new();
    let refused = |exe: &str| {
        WindowsLoginItem::new(Path::new(exe), &scratch.run(), &scratch.approved()).unwrap_err()
    };
    assert_eq!(
        refused(r#"C:\One "Launch"\OneLaunch.exe"#),
        ExeRefused::Quote
    );
    assert_eq!(
        refused(r#"C:\One Launch\OneLaunch.exe""#),
        ExeRefused::Quote
    );
    for not_full in [
        "OneLaunch.exe",
        r"One Launch\OneLaunch.exe",
        r"C:OneLaunch.exe",
        r"\One Launch\OneLaunch.exe",
        r"C:\",
        "",
        "C:\\One\0Launch\\OneLaunch.exe",
    ] {
        assert_eq!(refused(not_full), ExeRefused::NotFullPath, "{not_full:?}");
    }
    assert!(WindowsLoginItem::new(Path::new(r"\\server\share\OneLaunch.exe"), "a", "b").is_ok());
    assert_eq!(subkeys(&scratch.0), Vec::<String>::new());
}
