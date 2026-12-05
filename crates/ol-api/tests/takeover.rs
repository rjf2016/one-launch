#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_lite::future::block_on;
use ol_api::Backend;
use ol_api::log::{LogOptions, Logger};
use ol_model::LibrarySort;
use ol_platform_api::{DataProtector, ProtectError, Zeroizing};
use ol_store::{SCHEMA_VERSION, Store, database_path};
use ol_testkit::{Scratch, snapshot, testdata};
use ol_vault::{OsCryptVault, local_state_path};
use time::macros::datetime;

const VERSION: &str = "9.8.7";
const WAIT: Duration = Duration::from_secs(10);
const MASK: u8 = 0xa7;
const KEPT_LINE: &str =
    r#"INFO  [main] the earlier copy's files were kept for a rollback {"files":"#;
const FAILED_LINE: &str =
    "WARN  [main] the earlier copy's files could not be kept for a rollback\n";

struct Reversible;

impl DataProtector for Reversible {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, ProtectError> {
        Ok(plain.iter().rev().map(|byte| byte ^ MASK).collect())
    }

    fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, ProtectError> {
        Ok(Zeroizing::new(
            protected.iter().rev().map(|byte| byte ^ MASK).collect(),
        ))
    }
}

fn kept_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups").join("takeover")
}

fn names(folder: &Path) -> Vec<String> {
    snapshot(folder).into_keys().collect()
}

fn fixture() -> Scratch {
    Scratch::with_copy_of("api-takeover", &testdata("fixtures/data-folder"))
}

fn logged(data_dir: &Path, start: impl FnOnce(&Logger)) -> String {
    let logger = Logger::for_data_folder(data_dir, LogOptions::default());
    start(&logger);
    assert!(logger.flush(WAIT));
    let text = fs::read_to_string(logger.current_path()).unwrap();
    logger.close(WAIT);
    text
}

#[test]
fn an_electron_folder_keeps_its_database_and_its_key_as_they_were_before_the_start() {
    let scratch = fixture();
    let data_dir = scratch.path().to_path_buf();
    drop(OsCryptVault::open_or_create(&data_dir, &Reversible).unwrap());
    let key = fs::read(local_state_path(&data_dir)).unwrap();
    let database = fs::read(database_path(&data_dir)).unwrap();

    let log = logged(&data_dir, |logger| {
        let backend = Backend::logging_to(logger.log()).start_with_vault_of_data_folder(
            data_dir.clone(),
            VERSION,
            Box::new(Reversible),
        );
        block_on(backend.set_library_sort(LibrarySort::Name)).unwrap();
        block_on(backend.test_vault()).unwrap();
        backend.shut_down();
    });

    assert!(fs::read(database_path(&data_dir)).unwrap() != database);
    let kept = kept_dir(&data_dir);
    assert_eq!(names(&kept), ["Local State", "onelaunch.db"]);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == database);
    assert!(fs::read(kept.join("Local State")).unwrap() == key);
    assert_eq!(log.matches(KEPT_LINE).count(), 1);
    assert!(log.contains(&format!("{KEPT_LINE}2}}\n")));
    assert!(!log.contains("could not be kept"));
}

#[test]
fn a_database_the_start_migrates_is_kept_as_it_was() {
    let scratch = Scratch::new("api-takeover");
    let oldest = fs::read(testdata("fixtures/db/onelaunch-v1-oldest.db")).unwrap();
    fs::write(database_path(scratch.path()), &oldest).unwrap();

    let backend = Backend::start(scratch.path().to_path_buf(), VERSION);
    block_on(backend.library()).unwrap();
    backend.shut_down();

    let opened = Store::open_read_only(&database_path(scratch.path())).unwrap();
    assert_eq!(opened.schema_on_disk, SCHEMA_VERSION);
    drop(opened);
    let kept = kept_dir(scratch.path());
    assert_eq!(names(&kept), ["onelaunch.db"]);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == oldest);
}

#[test]
fn a_start_on_this_pc_keeps_the_database_before_it_makes_the_key() {
    let scratch = fixture();
    let data_dir = scratch.path().to_path_buf();
    let database = fs::read(database_path(&data_dir)).unwrap();
    let launchers_dir = scratch.join("launchers");
    ol_sim::lay_down(
        &testdata("fixtures/dev-only/fake-launchers/all-four"),
        &testdata("fixtures/launchers"),
        &launchers_dir,
    )
    .unwrap();
    let fake = ol_sim::materialize(
        &launchers_dir,
        &data_dir,
        datetime!(2026-11-06 16:46:23 UTC),
    )
    .unwrap();
    assert!(!local_state_path(&data_dir).exists());

    let backend = Backend::start_on_this_pc(
        data_dir.clone(),
        VERSION,
        ol_api::launchers::on_this_pc(fake.platform.clone(), &fake.folders()),
        Box::new(Reversible),
        None,
    )
    .unwrap();
    block_on(backend.library()).unwrap();
    backend.shut_down();

    assert!(local_state_path(&data_dir).is_file());
    let kept = kept_dir(&data_dir);
    assert_eq!(names(&kept), ["onelaunch.db"]);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == database);
}

#[test]
fn a_second_start_copies_nothing_and_changes_nothing_that_was_kept() {
    let scratch = fixture();
    let data_dir = scratch.path().to_path_buf();
    drop(OsCryptVault::open_or_create(&data_dir, &Reversible).unwrap());
    let start = |sort| {
        logged(&data_dir, |logger| {
            let backend = Backend::logging_to(logger.log()).start_with_vault_of_data_folder(
                data_dir.clone(),
                VERSION,
                Box::new(Reversible),
            );
            block_on(backend.set_library_sort(sort)).unwrap();
            backend.shut_down();
        })
    };
    let first = start(LibrarySort::Name);
    let kept = snapshot(&kept_dir(&data_dir));
    assert_eq!(kept.len(), 2);

    fs::write(local_state_path(&data_dir), b"{}").unwrap();
    let second = start(LibrarySort::LastPlayed);
    assert!(snapshot(&kept_dir(&data_dir)) == kept);
    assert_eq!(first.matches(KEPT_LINE).count(), 1);
    assert_eq!(
        second.matches(KEPT_LINE).count(),
        1,
        "one log file for both"
    );
}

#[test]
fn a_fresh_folder_gets_the_mark_alone_and_keeps_nothing_this_build_wrote() {
    let scratch = Scratch::new("api-takeover");
    let data_dir = scratch.join("fresh").join("OneLaunch");
    let log = logged(&data_dir, |logger| {
        for _ in 0..2 {
            let backend = Backend::logging_to(logger.log()).start(data_dir.clone(), VERSION);
            block_on(backend.set_library_sort(LibrarySort::Name)).unwrap();
            backend.shut_down();
        }
    });
    assert!(kept_dir(&data_dir).is_dir());
    assert!(names(&kept_dir(&data_dir)).is_empty());
    assert!(!log.contains("the earlier copy's files"));
}

#[cfg(windows)]
#[test]
fn a_copy_that_fails_is_marked_as_not_kept_says_so_once_and_the_start_goes_on() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = fixture();
    let data_dir = scratch.path().to_path_buf();
    let key = local_state_path(&data_dir);
    fs::write(&key, b"stand-in local state").unwrap();
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&key)
        .unwrap();

    let log = logged(&data_dir, |logger| {
        let backend = Backend::logging_to(logger.log()).start(data_dir.clone(), VERSION);
        assert_eq!(block_on(backend.library()).unwrap().games.len(), 8);
        backend.shut_down();
    });
    assert_eq!(names(&kept_dir(&data_dir)), ["not-kept"]);
    assert_eq!(log.matches(FAILED_LINE).count(), 1);
    assert!(!log.contains(KEPT_LINE));
    drop(held);

    let log = logged(&data_dir, |logger| {
        let backend = Backend::logging_to(logger.log()).start(data_dir.clone(), VERSION);
        block_on(backend.library()).unwrap();
        backend.shut_down();
    });
    assert_eq!(names(&kept_dir(&data_dir)), ["not-kept"]);
    assert_eq!(log.matches(FAILED_LINE).count(), 1, "one log file for both");
    assert!(!log.contains(KEPT_LINE));
}

#[test]
fn the_doctor_s_read_makes_no_copy() {
    let scratch = fixture();
    let before = snapshot(scratch.path());
    assert!(ol_api::doctor::run_on_fixtures(scratch.path()).passed());
    ol_api::doctor::run(scratch.path(), &Reversible);
    assert!(fs::symlink_metadata(kept_dir(scratch.path())).is_err());
    assert!(snapshot(scratch.path()) == before);
}
