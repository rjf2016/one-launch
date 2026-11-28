#![forbid(unsafe_code)]

// `--data-dir=` as the installed Electron app reads it, held to the recorded cases of dataDirFromArgv.

use ol_services::data_dir_flag::{DataDirFlagError, data_dir_from_args};
use ol_testkit::vectors::{Answer, UNPAIRED, run};
use serde_json::{Value, json};

#[test]
fn every_recorded_case_of_data_dir_from_argv() {
    run(
        "l1/core/dataDirFromArgv.json",
        &[("lone-surrogate", UNPAIRED)],
        |case| {
            let args: Vec<&str> = case.args[0]
                .as_array()
                .expect("an argument list")
                .iter()
                .map(|arg| arg.as_str().expect("an argument"))
                .collect();
            match data_dir_from_args(&args) {
                Ok(folder) => Answer::Out(folder.map_or(Value::Null, Value::String)),
                Err(error) => {
                    Answer::Error(json!({ "name": "Error", "message": error.to_string() }))
                }
            }
        },
    );
}

#[test]
fn a_flag_that_names_nothing_usable_is_refused_in_the_electron_words() {
    assert_eq!(
        data_dir_from_args(&["x.exe", r"--data-dir=D:\a", r"--data-dir=D:\b"]),
        Err(DataDirFlagError::MoreThanOnce)
    );
    assert_eq!(
        data_dir_from_args(&["x.exe", r"--data-dir=D:\a", r"--data-dir=D:\b"])
            .unwrap_err()
            .to_string(),
        "--data-dir= was given more than once with different folders"
    );
    assert_eq!(
        data_dir_from_args(&["x.exe", "--data-dir= scratch "])
            .unwrap_err()
            .to_string(),
        r#"--data-dir= needs an absolute folder path, got "scratch""#
    );
    assert_eq!(
        data_dir_from_args(&["x.exe", r"--data-dir=D:\x\.."])
            .unwrap_err()
            .to_string(),
        r#"--data-dir= must name a folder, not the drive "D:\""#
    );
}

#[test]
fn a_usable_flag_names_its_folder_without_a_separator_at_the_end() {
    assert_eq!(data_dir_from_args(&["x.exe"]), Ok(None));
    assert_eq!(
        data_dir_from_args(&["x.exe", "--data-dir=D:/scratch/one/"]),
        Ok(Some(r"D:\scratch\one".to_owned()))
    );
    assert_eq!(
        data_dir_from_args(&[r"--data-dir=D:\a", r"--data-dir= D:\a "]),
        Ok(Some(r"D:\a".to_owned()))
    );
}
