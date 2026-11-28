#![forbid(unsafe_code)]

// Start with Windows through the backend, on a login item that exists only in the test: a run that hands in none, a copy that may and copies that may not, a port that fails, and the status read back after a set.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use ol_api::Backend;
use ol_api::install::{LoginItem, UpdateUnavailable};
use ol_api::log::{LogOptions, Logger};
use ol_platform_fake::MemoryLoginItem;
use ol_testkit::Scratch;

const VERSION: &str = "9.8.7";
const WAIT: Duration = Duration::from_secs(10);
const UNAVAILABLE: &str = "Start with Windows is not available for this copy of One Launch";

fn handed(backend: &Backend, copy: Result<(), UpdateUnavailable>) -> Arc<MemoryLoginItem> {
    let item = Arc::new(MemoryLoginItem::new());
    backend.use_login_item(Arc::clone(&item) as Arc<dyn LoginItem>, copy);
    item
}

#[test]
fn a_run_that_hands_in_no_login_item_is_a_development_copy() {
    let scratch = Scratch::new("api-autostart-none");
    let backend = Backend::start(scratch.join("data"), VERSION);
    let status = backend.autostart_status();
    assert!(!status.available && !status.open_at_login);
    let refused = backend.set_autostart(true).unwrap_err();
    assert_eq!(refused.code, "UNAVAILABLE");
    assert_eq!(refused.message, UNAVAILABLE);
    assert_eq!(backend.app_info().build, "Development");
    backend.shut_down();
}

#[test]
fn a_login_item_that_may_be_switched_does_not_make_the_build_a_packaged_one() {
    let scratch = Scratch::new("api-autostart-build");
    let backend = Backend::start(scratch.join("data"), VERSION);
    let _item = handed(&backend, Ok(()));
    assert!(backend.autostart_status().available);
    assert_eq!(backend.app_info().build, "Development");
    backend.shut_down();
}

#[test]
fn an_installed_copy_turns_it_on_and_off_through_the_port_and_logs_each_change() {
    let scratch = Scratch::new("api-autostart-on-off");
    let logger = Logger::for_data_folder(&scratch.join("data"), LogOptions::default());
    let backend = Backend::logging_to(logger.log()).start(scratch.join("data"), VERSION);
    let item = handed(&backend, Ok(()));

    let off = backend.autostart_status();
    assert!(off.available && !off.open_at_login);
    assert_eq!(item.reads(), 1);

    let on = backend.set_autostart(true).unwrap();
    assert!(on.available && on.open_at_login);
    assert!(item.is_on());
    assert_eq!(item.writes(), [true]);
    assert_eq!(item.reads(), 2, "the status after a set is read back");

    let off_again = backend.set_autostart(false).unwrap();
    assert!(off_again.available && !off_again.open_at_login);
    assert_eq!(item.writes(), [true, false]);
    assert_eq!(item.reads(), 3);
    assert!(!backend.autostart_status().open_at_login);
    assert_eq!(item.reads(), 4);

    backend.shut_down();
    assert!(logger.flush(WAIT));
    let text = fs::read_to_string(logger.current_path()).unwrap();
    let on_line = text
        .find(r#"[main:ipc] autostart updated {"openAtLogin":true}"#)
        .expect("the change to on is logged");
    let off_line = text
        .find(r#"[main:ipc] autostart updated {"openAtLogin":false}"#)
        .expect("the change to off is logged");
    assert!(on_line < off_line);
}

#[test]
fn a_copy_that_may_not_start_with_windows_never_asks_the_port() {
    for reason in [
        UpdateUnavailable::Development,
        UpdateUnavailable::CustomDataFolder,
        UpdateUnavailable::NotInstalled,
        UpdateUnavailable::AllUsersInstall,
    ] {
        let scratch = Scratch::new("api-autostart-unavailable");
        let backend = Backend::start(scratch.join("data"), VERSION);
        let item = handed(&backend, Err(reason));
        item.turn_on_by_hand();
        let status = backend.autostart_status();
        assert!(!status.available && !status.open_at_login, "{reason:?}");
        let refused = backend.set_autostart(true).unwrap_err();
        assert_eq!(refused.code, "UNAVAILABLE", "{reason:?}");
        assert_eq!(refused.message, UNAVAILABLE, "{reason:?}");
        assert_eq!(item.reads(), 0, "{reason:?}");
        assert!(item.writes().is_empty(), "{reason:?}");
        assert_eq!(backend.app_info().build, "Development", "{reason:?}");
        backend.shut_down();
    }
}

#[test]
fn a_port_that_fails_reads_as_off_or_says_so_in_fixed_words() {
    let scratch = Scratch::new("api-autostart-failing");
    let backend = Backend::start(scratch.join("data"), VERSION);
    let item = handed(&backend, Ok(()));
    item.turn_on_by_hand();
    item.fail_reads(true);
    let status = backend.autostart_status();
    assert!(status.available && !status.open_at_login);
    item.fail_reads(false);

    item.fail_writes(true);
    let refused = backend.set_autostart(false).unwrap_err();
    assert_eq!(refused.code, "INTERNAL");
    assert_eq!(
        refused.message,
        "Windows did not change whether One Launch starts at sign-in"
    );
    assert!(item.is_on());
    assert!(backend.autostart_status().open_at_login);
    backend.shut_down();
}

#[test]
fn the_status_after_a_set_is_what_windows_says_not_what_was_asked() {
    let scratch = Scratch::new("api-autostart-read-back");
    let backend = Backend::start(scratch.join("data"), VERSION);
    let item = handed(&backend, Ok(()));
    item.ignore_writes(true);
    let status = backend.set_autostart(true).unwrap();
    assert!(status.available && !status.open_at_login);
    assert_eq!(item.writes(), [true]);
    backend.shut_down();
}

#[test]
fn the_first_login_item_handed_in_is_the_one_used() {
    let scratch = Scratch::new("api-autostart-second");
    let backend = Backend::start(scratch.join("data"), VERSION);
    let first = handed(&backend, Ok(()));
    let second = handed(&backend, Err(UpdateUnavailable::Development));
    second.turn_on_by_hand();
    assert!(backend.set_autostart(true).unwrap().open_at_login);
    assert_eq!(first.writes(), [true]);
    assert!(second.writes().is_empty() && second.reads() == 0);
    backend.shut_down();
}
