// The real start of a downloaded installer, on copies of ol-test-child under names of their own in a scratch folder, each ended when its test ends. No installer is ever started.

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use ol_platform_api::{InstallerStart, ProcessLister, ProcessRunner};
use ol_platform_win::installer::WindowsInstallerStart;
use ol_platform_win::processes::WindowsProcesses;
use ol_testkit::Scratch;

const PATIENCE: Duration = Duration::from_secs(20);
const FILE_SHARE_READ: u32 = 0x1;

struct EndOnDrop(Vec<String>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        for image in &self.0 {
            let _ = WindowsProcesses::new().kill(image, true);
        }
        let deadline = Instant::now() + PATIENCE;
        while self
            .0
            .iter()
            .any(|image| WindowsProcesses::new().is_running(image).unwrap_or(false))
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn copy(folder: &Path, guard: &mut EndOnDrop) -> (PathBuf, String) {
    let image = format!("olrs-test-child-{}.exe", uuid::Uuid::new_v4().simple());
    let exe = folder.join(&image);
    fs::copy(env!("CARGO_BIN_EXE_ol-test-child"), &exe).unwrap();
    guard.0.push(image.clone());
    (exe, image)
}

fn until(what: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if what() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

fn runs(image: &str) -> bool {
    WindowsProcesses::new().is_running(image).unwrap()
}

fn echoed(echo: &Path) -> Vec<String> {
    assert!(
        until(|| fs::read_to_string(echo).is_ok_and(|text| text.lines().count() == 5)),
        "the copy did not write its arguments"
    );
    fs::read_to_string(echo)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_installer_runs_in_its_own_folder_with_exactly_the_arguments_given_in_their_order() {
    let scratch = Scratch::new("win-installer-start");
    let folder = scratch.join("one-launch-updater").join("pending");
    fs::create_dir_all(&folder).unwrap();
    let mut guard = EndOnDrop(Vec::new());
    let (exe, image) = copy(&folder, &mut guard);
    let echo = scratch.join("echo.txt");
    let echo_arg = format!("--echo={}", echo.display());

    assert!(
        WindowsInstallerStart::new().start(&exe, &["--updated", "/S", "--force-run", &echo_arg])
    );
    assert!(until(|| runs(&image)), "the copy is not running");
    let lines = echoed(&echo);
    assert!(lines[0].eq_ignore_ascii_case(&folder.display().to_string()));
    assert_eq!(
        lines[1..],
        ["--updated", "/S", "--force-run", echo_arg.as_str()]
    );
}

#[test]
fn an_installer_held_open_for_reading_only_still_starts() {
    let scratch = Scratch::new("win-installer-held");
    let mut guard = EndOnDrop(Vec::new());
    let (exe, image) = copy(scratch.path(), &mut guard);
    let held = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&exe)
        .unwrap();
    assert!(WindowsInstallerStart::new().start(&exe, &["--updated", "/S"]));
    assert!(until(|| runs(&image)), "the copy is not running");
    assert!(fs::remove_file(&exe).is_err());
    drop(held);
}

#[test]
fn a_start_windows_cannot_make_answers_false() {
    let scratch = Scratch::new("win-installer-refused");
    let start = WindowsInstallerStart::new();
    assert!(!start.start(
        &scratch.join("olrs-not-there-setup.exe"),
        &["--updated", "/S"]
    ));
    assert!(!start.start(Path::new("olrs-not-there-setup.exe"), &["--updated", "/S"]));
    assert!(!start.start(Path::new(r"pending\olrs-not-there-setup.exe"), &[]));
    assert!(!start.start(Path::new(""), &[]));
    assert!(!start.start(&scratch.join("VALORANT.exe"), &[]));
    assert!(!start.start(&scratch.join("one\"two.exe"), &[]));
}

#[test]
fn a_relative_path_is_refused_even_when_a_program_of_that_name_is_there() {
    let scratch = Scratch::new("win-installer-relative");
    let mut guard = EndOnDrop(Vec::new());
    let (exe, image) = copy(scratch.path(), &mut guard);
    let relative = Path::new("..")
        .join("..")
        .join(exe.strip_prefix(ol_testkit::workspace_root()).unwrap());
    assert!(relative.is_relative() && relative.exists());
    assert!(!WindowsInstallerStart::new().start(&relative, &["--updated", "/S"]));
    thread::sleep(Duration::from_millis(500));
    assert!(!runs(&image));
}
