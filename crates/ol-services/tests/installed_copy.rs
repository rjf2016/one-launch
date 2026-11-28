#![forbid(unsafe_code)]

// Which copies may update themselves and start with Windows: the recorded truth tables of updateAvailability and loginItemAvailable, and the cases of test/update-availability.test.ts and test/login-item.test.ts that are about these rules.

use std::cell::{Cell, RefCell};

use ol_services::install::{
    DataDirSource, INSTALL_LOCATION_VALUE, INSTALL_REGISTRY_KEY, INSTALLER_GUID, InstallInput,
    InstallLocation, UNINSTALLER_NAME, UpdateUnavailable, login_item_available, per_user_install,
    update_availability,
};
use ol_testkit::vectors::{Answer, Case, run};
use serde_json::{Value, json};

const EXE: &str = r"D:\Apps\One Launch\OneLaunch.exe";
const DIR: &str = r"D:\Apps\One Launch";

struct Machine {
    files: Vec<String>,
    location: InstallLocation,
    asked_files: RefCell<Vec<String>>,
    location_asked: Cell<usize>,
}

impl Machine {
    fn new(files: &[&str], location: InstallLocation) -> Self {
        Self {
            files: files.iter().map(|file| (*file).to_owned()).collect(),
            location,
            asked_files: RefCell::default(),
            location_asked: Cell::new(0),
        }
    }

    fn installed() -> Self {
        Self::new(
            &[&format!(r"{DIR}\{UNINSTALLER_NAME}")],
            InstallLocation::Found(DIR.to_owned()),
        )
    }

    fn with_location(location: InstallLocation) -> Self {
        Self {
            location,
            ..Self::installed()
        }
    }

    fn ask<T>(
        &self,
        installed_build: bool,
        source: DataDirSource,
        exe: &str,
        rule: impl FnOnce(&InstallInput<'_>) -> T,
    ) -> T {
        let file_exists = |path: &str| {
            self.asked_files.borrow_mut().push(path.to_owned());
            self.files.iter().any(|file| file == path)
        };
        let location = || {
            self.location_asked.set(self.location_asked.get() + 1);
            self.location.clone()
        };
        rule(&InstallInput {
            installed_build,
            data_dir_source: source,
            exe_path: exe,
            file_exists: &file_exists,
            install_location: &location,
        })
    }

    fn default_copy(&self) -> Result<(), UpdateUnavailable> {
        self.ask(true, DataDirSource::Default, EXE, per_user_install)
    }
}

fn source_of(name: &str) -> DataDirSource {
    match name {
        "default" => DataDirSource::Default,
        "flag" => DataDirSource::Flag,
        "env" => DataDirSource::Env,
        other => panic!("no data folder source {other}"),
    }
}

fn location_of(recorded: &Value) -> InstallLocation {
    match recorded {
        Value::Null => InstallLocation::Missing,
        Value::String(text) => InstallLocation::Found(text.clone()),
        Value::Object(fields) if fields.contains_key("reject") => InstallLocation::Unreadable,
        other => panic!("not a recorded location: {other}"),
    }
}

fn recorded_call<T>(case: &Case, rule: impl FnOnce(&InstallInput<'_>) -> T) -> (T, Value, usize) {
    let input = &case.args[0];
    let files: Vec<&str> = input["existingFiles"]
        .as_array()
        .expect("a list of files")
        .iter()
        .map(|file| file.as_str().expect("a path"))
        .collect();
    let machine = Machine::new(&files, location_of(&input["location"]));
    let answer = machine.ask(
        input["isPackaged"].as_bool().expect("isPackaged"),
        source_of(input["dataDirSource"].as_str().expect("a source")),
        input["execPath"].as_str().expect("an exe path"),
        rule,
    );
    let asked = json!(machine.asked_files.borrow().clone());
    (answer, asked, machine.location_asked.get())
}

fn availability(answer: Result<(), UpdateUnavailable>) -> Value {
    match answer {
        Ok(()) => json!({ "ok": true }),
        Err(reason) => json!({ "ok": false, "reason": reason.as_str() }),
    }
}

#[test]
fn every_recorded_case_of_update_availability() {
    run("l1/core/updateAvailability.json", &[], |case| {
        let scripted_feed = case.args[0]["testFeed"].as_bool().expect("testFeed");
        let (answer, asked, location_asked) =
            recorded_call(case, |input| update_availability(scripted_feed, input));
        Answer::Out(json!({
            "result": availability(answer),
            "fileExists": asked,
            "locationAsked": location_asked,
        }))
    });
}

#[test]
fn every_recorded_case_of_login_item_available() {
    run("l1/core/loginItemAvailable.json", &[], |case| {
        let (answer, asked, location_asked) = recorded_call(case, login_item_available);
        Answer::Out(json!({
            "result": answer,
            "fileExists": asked,
            "locationAsked": location_asked,
        }))
    });
}

#[test]
fn the_installer_key_is_named_after_its_guid() {
    assert_eq!(INSTALLER_GUID, "37275e3e-77ba-54aa-bc32-31551d28dc0d");
    assert_eq!(INSTALL_REGISTRY_KEY, format!(r"Software\{INSTALLER_GUID}"));
    assert_eq!(INSTALL_LOCATION_VALUE, "InstallLocation");
    assert_eq!(UNINSTALLER_NAME, "Uninstall OneLaunch.exe");
}

#[test]
fn an_installed_per_user_copy_on_the_default_data_folder_may_update() {
    assert_eq!(Machine::installed().default_copy(), Ok(()));
    let shouted =
        Machine::with_location(InstallLocation::Found(format!(r"{}\", DIR.to_uppercase())));
    assert_eq!(shouted.default_copy(), Ok(()));
}

#[test]
fn a_development_run_a_scratch_data_folder_and_a_loose_copy_may_not() {
    let machine = Machine::installed();
    assert_eq!(
        machine.ask(false, DataDirSource::Default, EXE, per_user_install),
        Err(UpdateUnavailable::Development)
    );
    assert_eq!(
        machine.ask(true, DataDirSource::Flag, EXE, per_user_install),
        Err(UpdateUnavailable::CustomDataFolder)
    );
    assert_eq!(
        machine.ask(true, DataDirSource::Env, EXE, per_user_install),
        Err(UpdateUnavailable::CustomDataFolder)
    );
    assert_eq!(
        machine.ask(
            true,
            DataDirSource::Default,
            r"D:\repo\dist\win-unpacked\OneLaunch.exe",
            per_user_install
        ),
        Err(UpdateUnavailable::NotInstalled)
    );
    assert_eq!(
        machine.asked_files.borrow().as_slice(),
        [r"D:\repo\dist\win-unpacked\Uninstall OneLaunch.exe"],
        "the uninstaller is looked for only once the build and the data folder pass"
    );
    assert_eq!(machine.location_asked.get(), 0);
}

#[test]
fn an_install_for_all_users_may_not_whatever_the_registry_says() {
    for location in [
        InstallLocation::Missing,
        InstallLocation::Found(String::new()),
        InstallLocation::Found(r"D:\Elsewhere".to_owned()),
        InstallLocation::Unreadable,
    ] {
        let machine = Machine::with_location(location.clone());
        assert_eq!(
            machine.default_copy(),
            Err(UpdateUnavailable::AllUsersInstall),
            "{location:?}"
        );
        assert_eq!(machine.location_asked.get(), 1);
    }
}

#[test]
fn a_scripted_feed_lets_any_copy_update_without_looking_at_the_install() {
    let machine = Machine::new(&[], InstallLocation::Unreadable);
    assert_eq!(
        machine.ask(
            false,
            DataDirSource::Flag,
            EXE,
            |input| update_availability(true, input)
        ),
        Ok(())
    );
    assert!(machine.asked_files.borrow().is_empty());
    assert_eq!(machine.location_asked.get(), 0);
    assert_eq!(
        machine.ask(
            false,
            DataDirSource::Flag,
            EXE,
            |input| update_availability(false, input)
        ),
        Err(UpdateUnavailable::Development)
    );
}

#[test]
fn start_with_windows_only_for_a_per_user_install_on_the_default_data_folder() {
    let machine = Machine::installed();
    assert!(machine.ask(true, DataDirSource::Default, EXE, login_item_available));
    assert!(!machine.ask(false, DataDirSource::Default, EXE, login_item_available));
    assert!(!machine.ask(true, DataDirSource::Flag, EXE, login_item_available));
    assert!(!machine.ask(true, DataDirSource::Env, EXE, login_item_available));
    assert!(!machine.ask(
        true,
        DataDirSource::Default,
        r"D:\repo\dist\win-unpacked\OneLaunch.exe",
        login_item_available
    ));
    let all_users = Machine::with_location(InstallLocation::Missing);
    assert!(!all_users.ask(true, DataDirSource::Default, EXE, login_item_available));
}
