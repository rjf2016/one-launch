#![forbid(unsafe_code)]

use std::fs;
use std::time::Duration;

use ol_api::Backend;
use ol_api::install::declare_installed_build;
use ol_api::log::{LogOptions, Logger};
use ol_testkit::Scratch;

const WAIT: Duration = Duration::from_secs(10);

// The only test in this file: the declaration holds for the whole process.
#[test]
fn a_build_declared_installed_says_packaged_in_the_build_row_and_the_starting_line() {
    declare_installed_build();
    let scratch = Scratch::new("api-installed-build");
    let logger = Logger::for_data_folder(&scratch.join("data"), LogOptions::default());
    let backend = Backend::logging_to(logger.log()).start(scratch.join("data"), "9.8.7");
    assert_eq!(backend.app_info().build, "Packaged");
    backend.shut_down();
    assert!(logger.flush(WAIT));
    let text = fs::read_to_string(logger.current_path()).unwrap();
    let starting = text
        .lines()
        .find(|line| line.contains("starting {"))
        .expect("the starting line is logged");
    assert!(starting.contains(r#""build":"Packaged""#), "{starting}");
}
