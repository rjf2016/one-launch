#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::time::Duration;

use ol_model::LauncherId;
use ol_platform_fake::{FakeClock, OpLog, ScratchFiles};
use ol_services::backup::{BackupFile, BackupService, SnapshotRequest};
use ol_services::data_folder::{Kept, keep_for_rollback, keep_for_rollback_waiting, rollback_dir};
use ol_services::doctor::{VaultState, examine};
use ol_store::{Store, database_backups_dir, database_path};
use ol_testkit::{Scratch, snapshot, testdata};
use ol_vault::{FakeVault, local_state_path};
use serde_json::Map;
use time::macros::datetime;

const LOCAL_STATE: &[u8] = b"{\"os_crypt\":{\"encrypted_key\":\"stand-in\"}}";

fn electron_folder() -> Scratch {
    let scratch = Scratch::with_copy_of("takeover", &testdata("fixtures/data-folder"));
    let key = local_state_path(scratch.path());
    fs::create_dir_all(key.parent().unwrap()).unwrap();
    fs::write(key, LOCAL_STATE).unwrap();
    scratch
}

fn names(folder: &Path) -> Vec<String> {
    snapshot(folder).into_keys().collect()
}

#[expect(
    clippy::disallowed_methods,
    reason = "std makes no junction, and a junction is what a test of a junction needs"
)]
fn junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink /J failed");
}

#[test]
fn the_database_and_the_key_are_kept_byte_for_byte_and_only_once() {
    let scratch = electron_folder();
    let database = fs::read(database_path(scratch.path())).unwrap();

    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(2));
    let kept = rollback_dir(scratch.path());
    assert_eq!(kept, scratch.join("backups").join("takeover"));
    assert_eq!(names(&kept), ["Local State", "onelaunch.db"]);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == database);
    assert!(fs::read(kept.join("Local State")).unwrap() == LOCAL_STATE);

    let before = snapshot(&kept);
    fs::write(local_state_path(scratch.path()), b"changed").unwrap();
    fs::write(database_path(scratch.path()), b"changed").unwrap();
    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Earlier);
    assert!(snapshot(&kept) == before);
}

#[test]
fn the_journal_files_of_a_database_that_was_not_closed_come_along() {
    let scratch = electron_folder();
    let database = database_path(scratch.path());
    fs::write(database.with_file_name("onelaunch.db-wal"), b"stand-in wal").unwrap();
    fs::write(database.with_file_name("onelaunch.db-shm"), b"stand-in shm").unwrap();

    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(4));
    let kept = rollback_dir(scratch.path());
    assert_eq!(
        names(&kept),
        [
            "Local State",
            "onelaunch.db",
            "onelaunch.db-shm",
            "onelaunch.db-wal"
        ]
    );
    assert!(fs::read(kept.join("onelaunch.db-wal")).unwrap() == b"stand-in wal");
    assert!(fs::read(kept.join("onelaunch.db-shm")).unwrap() == b"stand-in shm");
}

#[test]
fn a_folder_without_a_database_gets_the_mark_alone() {
    let scratch = Scratch::new("takeover");
    let data_dir = scratch.join("OneLaunch");
    assert_eq!(keep_for_rollback(&data_dir).unwrap(), Kept::Now(0));
    assert!(names(&rollback_dir(&data_dir)).is_empty());

    let (store, _) = Store::open(&database_path(&data_dir)).unwrap();
    drop(store);
    assert_eq!(keep_for_rollback(&data_dir).unwrap(), Kept::Earlier);
    assert!(names(&rollback_dir(&data_dir)).is_empty());

    let keyed = Scratch::new("takeover");
    let key = local_state_path(keyed.path());
    fs::create_dir_all(key.parent().unwrap()).unwrap();
    fs::write(key, LOCAL_STATE).unwrap();
    assert_eq!(keep_for_rollback(keyed.path()).unwrap(), Kept::Now(0));
    assert!(names(&rollback_dir(keyed.path())).is_empty());
}

#[test]
fn a_database_without_a_key_is_kept_alone() {
    let scratch = Scratch::with_copy_of("takeover", &testdata("fixtures/data-folder"));
    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(1));
    assert_eq!(names(&rollback_dir(scratch.path())), ["onelaunch.db"]);
}

#[cfg(windows)]
#[test]
fn a_link_or_a_folder_in_a_file_s_place_is_not_followed() {
    let scratch = Scratch::with_copy_of("takeover", &testdata("fixtures/data-folder"));
    let away = scratch.join("away");
    fs::create_dir_all(&away).unwrap();
    fs::write(away.join("Local State"), LOCAL_STATE).unwrap();
    fs::remove_dir_all(scratch.join("chromium")).unwrap();
    junction(&scratch.join("chromium"), &away);
    let database = database_path(scratch.path());
    fs::create_dir_all(database.with_file_name("onelaunch.db-wal")).unwrap();
    junction(&database.with_file_name("onelaunch.db-shm"), &away);

    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(1));
    assert_eq!(names(&rollback_dir(scratch.path())), ["onelaunch.db"]);

    let inside = Scratch::with_copy_of("takeover", &testdata("fixtures/data-folder"));
    let key = local_state_path(inside.path());
    junction(&key, &away);
    assert_eq!(keep_for_rollback(inside.path()).unwrap(), Kept::Now(1));
    assert_eq!(names(&rollback_dir(inside.path())), ["onelaunch.db"]);
    assert!(fs::read(away.join("Local State")).unwrap() == LOCAL_STATE);
}

#[cfg(windows)]
#[test]
fn a_copy_that_fails_every_try_is_marked_as_not_kept_and_never_made_later() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = electron_folder();
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(local_state_path(scratch.path()))
        .unwrap();
    assert!(keep_for_rollback_waiting(scratch.path(), |_| {}).is_err());
    let kept = rollback_dir(scratch.path());
    assert_eq!(names(&kept), ["not-kept"]);
    assert!(fs::read(kept.join("not-kept")).unwrap().is_empty());
    let mut expected = names(&testdata("fixtures/data-folder/backups"));
    expected.push("takeover/".to_owned());
    expected.push("takeover/not-kept".to_owned());
    expected.sort();
    assert_eq!(names(&scratch.join("backups")), expected);
    drop(held);

    fs::write(
        database_path(scratch.path()),
        b"written by this build in between",
    )
    .unwrap();
    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Earlier);
    assert_eq!(names(&kept), ["not-kept"]);
    assert!(fs::symlink_metadata(scratch.join("backups").join("takeover.partial")).is_err());
}

#[test]
fn a_mark_that_is_there_is_never_written_into() {
    let scratch = electron_folder();
    let kept = rollback_dir(scratch.path());
    fs::create_dir_all(&kept).unwrap();
    fs::write(kept.join("onelaunch.db"), b"put there by hand").unwrap();
    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Earlier);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == b"put there by hand");
    assert_eq!(names(&kept), ["onelaunch.db"]);
}

#[test]
fn the_snapshots_their_pruning_the_copies_of_the_database_and_the_doctor_do_not_see_the_kept_files()
{
    let scratch = electron_folder();
    let doctor_before = examine(scratch.path(), &VaultState::StandIn(&FakeVault));
    let clock = FakeClock::starting_at(datetime!(2026-11-06 16:46:23 UTC));
    let files = ScratchFiles::new(&[scratch.path()], OpLog::new());
    let backups = BackupService::new(scratch.path(), 1, &files, &clock, &FakeVault);
    let listed = || {
        LauncherId::ALL.map(|launcher| {
            backups
                .list(launcher)
                .unwrap()
                .into_iter()
                .map(|snapshot| snapshot.id)
                .collect::<Vec<_>>()
        })
    };
    let before = listed();

    keep_for_rollback(scratch.path()).unwrap();
    let kept = snapshot(&rollback_dir(scratch.path()));
    assert_eq!(kept.len(), 2);
    assert_eq!(listed(), before);
    assert_eq!(
        examine(scratch.path(), &VaultState::StandIn(&FakeVault)),
        doctor_before
    );

    let source = scratch.join("loginusers.vdf");
    fs::write(&source, "\"users\"\n{\n}\n").unwrap();
    let source = source.to_string_lossy().into_owned();
    for _ in 0..3 {
        backups
            .snapshot(&SnapshotRequest {
                launcher: LauncherId::Steam,
                reason: "Before switching",
                files: &[BackupFile {
                    source: &source,
                    relative: "config/loginusers.vdf",
                    sensitive: false,
                }],
                meta: Map::new(),
                protect: None,
                pinned: None,
            })
            .unwrap();
    }

    let (store, _) = Store::open(&database_path(scratch.path())).unwrap();
    for minute in 0..4 {
        store
            .backup(
                &database_backups_dir(scratch.path()),
                2,
                datetime!(2026-11-07 10:00:00 UTC) + time::Duration::minutes(minute),
            )
            .unwrap();
    }
    assert_eq!(
        fs::read_dir(database_backups_dir(scratch.path()))
            .unwrap()
            .count(),
        2
    );
    assert!(snapshot(&rollback_dir(scratch.path())) == kept);
}

#[test]
fn a_leftover_partial_copy_is_replaced_by_a_whole_one() {
    let scratch = electron_folder();
    let backups = scratch.join("backups");
    let partial = backups.join("takeover.partial");
    fs::create_dir_all(&partial).unwrap();
    let database = fs::read(database_path(scratch.path())).unwrap();
    fs::write(
        partial.join("onelaunch.db"),
        &database[..database.len() / 2],
    )
    .unwrap();

    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(2));
    let kept = rollback_dir(scratch.path());
    assert_eq!(names(&kept), ["Local State", "onelaunch.db"]);
    assert!(fs::read(kept.join("onelaunch.db")).unwrap() == database);
    assert!(fs::read(kept.join("Local State")).unwrap() == LOCAL_STATE);
    assert!(fs::symlink_metadata(&partial).is_err());
}

#[cfg(windows)]
#[test]
fn a_link_in_the_place_of_the_partial_copy_is_refused_and_not_followed() {
    let scratch = electron_folder();
    let away = scratch.join("away");
    fs::create_dir_all(&away).unwrap();
    fs::write(away.join("onelaunch.db"), b"not to be touched").unwrap();
    junction(&scratch.join("backups").join("takeover.partial"), &away);

    assert!(keep_for_rollback_waiting(scratch.path(), |_| {}).is_err());
    assert_eq!(names(&rollback_dir(scratch.path())), ["not-kept"]);
    assert_eq!(names(&away), ["onelaunch.db"]);
    assert!(fs::read(away.join("onelaunch.db")).unwrap() == b"not to be touched");
}

#[cfg(windows)]
#[test]
fn a_source_busy_for_the_first_try_only_is_copied_on_the_next() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = electron_folder();
    let mut held = Some(
        OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(local_state_path(scratch.path()))
            .unwrap(),
    );
    let mut waits = Vec::new();
    let kept = keep_for_rollback_waiting(scratch.path(), |wait| {
        assert!(fs::symlink_metadata(rollback_dir(scratch.path())).is_err());
        assert!(fs::symlink_metadata(scratch.join("backups").join("takeover.partial")).is_err());
        waits.push(wait);
        held = None;
    });
    assert_eq!(kept.unwrap(), Kept::Now(2));
    assert_eq!(waits, [Duration::from_millis(300)]);
    assert_eq!(
        names(&rollback_dir(scratch.path())),
        ["Local State", "onelaunch.db"]
    );
}

#[cfg(windows)]
#[test]
fn a_source_busy_for_all_ten_tries_leaves_the_mark_alone() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = electron_folder();
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(local_state_path(scratch.path()))
        .unwrap();
    let mut waits = Vec::new();
    assert!(
        keep_for_rollback_waiting(scratch.path(), |wait| {
            assert!(fs::symlink_metadata(rollback_dir(scratch.path())).is_err());
            waits.push(wait);
        })
        .is_err()
    );
    assert_eq!(waits, [Duration::from_millis(300); 9]);
    assert_eq!(names(&rollback_dir(scratch.path())), ["not-kept"]);
    assert!(fs::symlink_metadata(scratch.join("backups").join("takeover.partial")).is_err());
    drop(held);
}

#[test]
fn a_start_ended_in_the_middle_of_its_tries_is_tried_again_at_the_next() {
    let scratch = electron_folder();
    let partial = scratch.join("backups").join("takeover.partial");
    fs::create_dir_all(&partial).unwrap();
    fs::write(partial.join("Local State.partial"), b"cut off").unwrap();
    assert_eq!(keep_for_rollback(scratch.path()).unwrap(), Kept::Now(2));
    assert_eq!(
        names(&rollback_dir(scratch.path())),
        ["Local State", "onelaunch.db"]
    );
}
