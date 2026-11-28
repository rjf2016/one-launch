use std::fs;

use ol_platform_api::{FileReader, FileWriter, contract};
use ol_platform_win::files::WindowsFiles;
use ol_testkit::Scratch;

fn text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_file_port_contract_holds() {
    let scratch = Scratch::new("win-files-contract");
    contract::files(&WindowsFiles, &text(scratch.path()));
}

#[test]
fn a_plain_read_takes_a_plain_file_and_follows_no_link() {
    let scratch = Scratch::new("win-files-plain");
    let file = scratch.join("lockfile");
    fs::write(&file, b"0123456789").unwrap();
    assert_eq!(
        WindowsFiles.read_plain_range(&text(&file), 2, 3).unwrap(),
        Some(b"234".to_vec())
    );
    assert_eq!(
        WindowsFiles.read_plain_range(&text(&file), 7, 100).unwrap(),
        Some(b"789".to_vec())
    );
    assert_eq!(
        WindowsFiles
            .read_plain_range(&text(&scratch.join("missing")), 0, 10)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    let folder = scratch.join("folder");
    fs::create_dir(&folder).unwrap();
    assert!(!matches!(
        WindowsFiles.read_plain_range(&text(&folder), 0, 10),
        Ok(Some(_))
    ));

    let link = scratch.join("linked");
    if std::os::windows::fs::symlink_file(&file, &link).is_err() {
        // Without developer mode or an elevated prompt Windows lets nobody make a symbolic link.
        eprintln!("not run: this user may not make a symbolic link");
        return;
    }
    assert_eq!(
        WindowsFiles.read_range(&text(&link), 0, 10).unwrap(),
        b"0123456789",
        "a plain read follows the link"
    );
    assert_eq!(
        WindowsFiles.read_plain_range(&text(&link), 0, 10).unwrap(),
        None
    );
    let dangling = scratch.join("dangling");
    std::os::windows::fs::symlink_file(scratch.join("nowhere"), &dangling).unwrap();
    assert_eq!(
        WindowsFiles
            .read_plain_range(&text(&dangling), 0, 10)
            .unwrap(),
        None
    );
}

#[test]
fn a_read_only_target_is_refused_and_left_as_it_was() {
    let scratch = Scratch::new("win-files-read-only");
    let kept = scratch.join("kept.txt");
    let locked = scratch.join("locked.txt");
    fs::write(&kept, b"old").unwrap();
    fs::write(&locked, b"old").unwrap();
    let mut read_only = fs::metadata(&locked).unwrap().permissions();
    read_only.set_readonly(true);
    fs::set_permissions(&locked, read_only.clone()).unwrap();

    let written = WindowsFiles.write_atomic(&[(&text(&kept), b"new"), (&text(&locked), b"new")]);
    assert!(written.is_err());
    assert_eq!(fs::read(&kept).unwrap(), b"old");
    assert_eq!(fs::read(&locked).unwrap(), b"old");
    let names: Vec<String> = ol_testkit::snapshot(scratch.path()).into_keys().collect();
    assert_eq!(names, ["kept.txt", "locked.txt"]);

    allow_writes(&locked, read_only);
}

#[expect(
    clippy::permissions_set_readonly_false,
    reason = "the test's own file, made writable again so its folder can be removed"
)]
fn allow_writes(file: &std::path::Path, mut permissions: fs::Permissions) {
    permissions.set_readonly(false);
    fs::set_permissions(file, permissions).unwrap();
}
