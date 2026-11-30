use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};

use ol_services::updates::manifest::sha512_of_file;
use ol_services::whats_new::{Item, Section};

use super::*;
use crate::installer::feed;
use crate::release::tests::{TestKey, refusal, scratch};

const VERSION: &str = "1.2.3";
const TAG: &str = "v1.2.3";
const COMMIT: &str = "1111111111111111111111111111111111111111";
const NOTES: &str = "The notes.\n";
const RUN_URL: &str = "https://github.example/runs/7";

fn build(dir: &Path, content: &str) -> (PathBuf, PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let name = installer_name(VERSION);
    let installer = dir.join(&name);
    fs::write(&installer, content).unwrap();
    let sha512 = sha512_of_file(&installer).unwrap();
    let size = fs::metadata(&installer).unwrap().len();
    let manifest = dir.join(MANIFEST_NAME);
    fs::write(
        &manifest,
        feed::latest_yml(VERSION, &name, &sha512, size, "2026-11-28T00:00:00.000Z"),
    )
    .unwrap();
    (installer, manifest)
}

fn signed_folder(dir: &Path, content: &str, key: &TestKey) -> PathBuf {
    let (installer, manifest) = build(dir, content);
    let signed = sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &[key.release_key()],
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    fs::rename(signed.path, manifest).unwrap();
    dir.to_owned()
}

fn built_line(installer: &Path) -> String {
    feed::built_line(
        &installer_name(VERSION),
        fs::metadata(installer).unwrap().len(),
        &sha512_of_file(installer).unwrap(),
    )
}

fn log_with(lines: &[String]) -> String {
    let mut log = String::from(
        "release\tSet up job\t2026-11-29T02:17:01.0000000Z Current runner version: '2.330.0'\n",
    );
    for line in lines {
        log.push_str(&format!(
            "release\tBuild the installer\t2026-11-29T02:29:47.0773039Z {line}\n"
        ));
    }
    log.push_str("release\tFresh install\t2026-11-29T02:30:00.0000000Z ok\n");
    log
}

fn run(id: u64, status: &str, conclusion: &str, commit: &str) -> Run {
    Run {
        database_id: id,
        status: Some(status.to_owned()),
        conclusion: Some(conclusion.to_owned()),
        head_sha: commit.to_owned(),
        head_branch: Some(TAG.to_owned()),
        url: format!("https://github.example/runs/{id}"),
    }
}

fn listed(tag: &str, draft: bool, latest: bool) -> Listed {
    Listed {
        tag_name: tag.to_owned(),
        is_draft: draft,
        is_prerelease: false,
        is_latest: latest,
    }
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

struct FakeHub {
    runs: RefCell<Vec<Run>>,
    log: RefCell<String>,
    artifact: PathBuf,
    store: PathBuf,
    listed: RefCell<Vec<Listed>>,
    calls: RefCell<Vec<String>>,
    drafted: RefCell<Option<(String, String)>>,
    named_latest: Cell<bool>,
    swap_at_publish: RefCell<Option<PathBuf>>,
    higher_at_publish: Cell<bool>,
}

impl FakeHub {
    fn call(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

impl Hub for FakeHub {
    fn runs(&self) -> Result<Vec<Run>> {
        self.call("runs".to_owned());
        Ok(self.runs.borrow().clone())
    }

    fn log(&self, run: u64) -> Result<String> {
        self.call(format!("log {run}"));
        Ok(self.log.borrow().clone())
    }

    fn download_run(&self, run: u64, name: &str, dir: &Path) -> Result<()> {
        self.call(format!("download_run {run} {name}"));
        copy_all(&self.artifact, dir);
        Ok(())
    }

    fn releases(&self) -> Result<Vec<Listed>> {
        self.call("releases".to_owned());
        Ok(self.listed.borrow().clone())
    }

    fn create_draft(&self, tag: &str, title: &str, notes: &Path, files: [&Path; 2]) -> Result<()> {
        self.call(format!("create_draft {tag}"));
        let to = self.store.join(tag);
        fs::create_dir_all(&to)?;
        for file in files {
            fs::copy(file, to.join(file.file_name().unwrap()))?;
        }
        *self.drafted.borrow_mut() = Some((title.to_owned(), fs::read_to_string(notes)?));
        self.listed.borrow_mut().push(listed(tag, true, false));
        Ok(())
    }

    fn assets(&self, tag: &str) -> Result<Vec<String>> {
        self.call(format!("assets {tag}"));
        Ok(fs::read_dir(self.store.join(tag))?
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect())
    }

    fn download_release(&self, tag: &str, names: [&str; 2], dir: &Path) -> Result<()> {
        self.call(format!("download_release {tag}"));
        fs::create_dir_all(dir)?;
        for name in names {
            fs::copy(self.store.join(tag).join(name), dir.join(name))?;
        }
        Ok(())
    }

    fn publish(&self, tag: &str) -> Result<()> {
        self.call(format!("publish {tag}"));
        if let Some(from) = self.swap_at_publish.borrow().as_ref() {
            copy_all(from, &self.store.join(tag));
        }
        if self.higher_at_publish.get() {
            self.listed
                .borrow_mut()
                .push(listed("v3.0.0", false, false));
        }
        let latest = self.named_latest.get();
        for release in self.listed.borrow_mut().iter_mut() {
            if release.tag_name == tag {
                release.is_draft = false;
                release.is_latest = latest;
            } else if latest {
                release.is_latest = false;
            }
        }
        Ok(())
    }
}

type Change = Box<dyn Fn(&FakeHub)>;

struct World {
    dir: PathBuf,
    key: TestKey,
    hub: FakeHub,
    signs: Cell<u32>,
    asked: RefCell<Option<String>>,
    while_asked: RefCell<Option<Change>>,
}

fn world(name: &str) -> World {
    let dir = scratch(&format!("publish-{name}"));
    let (installer, _) = build(&dir.join("artifact"), "the installer the run built");
    let hub = FakeHub {
        runs: RefCell::new(vec![run(7, "completed", "success", COMMIT)]),
        log: RefCell::new(log_with(&[built_line(&installer)])),
        artifact: dir.join("artifact"),
        store: dir.join("github"),
        listed: RefCell::new(vec![listed("v1.2.2", false, true)]),
        calls: RefCell::new(Vec::new()),
        drafted: RefCell::new(None),
        named_latest: Cell::new(true),
        swap_at_publish: RefCell::new(None),
        higher_at_publish: Cell::new(false),
    };
    World {
        dir,
        key: TestKey::new(1),
        hub,
        signs: Cell::new(0),
        asked: RefCell::new(None),
        while_asked: RefCell::new(None),
    }
}

impl World {
    fn go(&self, work: &str, answer: bool) -> Result<Outcome> {
        let work = self.dir.join(work);
        fs::create_dir(&work).unwrap();
        let keys = [self.key.release_key()];
        let plan = Plan {
            version: VERSION,
            commit: COMMIT,
            notes: NOTES,
            work: &work,
            keys: &keys,
        };
        release(
            &plan,
            &self.hub,
            |payload| {
                self.signs.set(self.signs.get() + 1);
                Ok(self.key.sign(payload))
            },
            |ready| {
                *self.asked.borrow_mut() = Some(format!("{ready:?}"));
                if let Some(change) = self.while_asked.borrow().as_ref() {
                    change(&self.hub);
                }
                Ok(answer)
            },
        )
    }

    fn calls(&self) -> Vec<String> {
        self.hub.calls.borrow().clone()
    }

    fn did(&self, call: &str) -> bool {
        self.calls().iter().any(|made| made.starts_with(call))
    }

    fn stored(&self, name: &str) -> String {
        fs::read_to_string(self.hub.store.join(TAG).join(name)).unwrap()
    }

    fn put_draft(&self, from: &Path) {
        copy_all(from, &self.hub.store.join(TAG));
        self.hub.listed.borrow_mut().push(listed(TAG, true, false));
    }

    fn nothing_left_github(&self) {
        assert_eq!(self.signs.get(), 0);
        assert!(!self.did("create_draft"));
        assert!(!self.did("publish"));
        assert!(self.asked.borrow().is_none());
    }

    fn end(self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn a_green_run_becomes_a_signed_draft_that_is_checked_and_then_published() {
    let world = world("happy");
    assert_eq!(world.go("work", true).unwrap(), Outcome::Published);
    assert_eq!(
        world.calls(),
        [
            "runs",
            "log 7",
            "releases",
            "download_run 7 OneLaunch-v1.2.3",
            "create_draft v1.2.3",
            "assets v1.2.3",
            "download_release v1.2.3",
            "releases",
            "assets v1.2.3",
            "download_release v1.2.3",
            "publish v1.2.3",
            "releases",
            "assets v1.2.3",
            "download_release v1.2.3",
        ]
    );
    assert_eq!(world.signs.get(), 1);
    assert_eq!(
        *world.hub.drafted.borrow(),
        Some(("One Launch 1.2.3".to_owned(), NOTES.to_owned()))
    );
    let manifest = world.stored(MANIFEST_NAME);
    assert!(manifest.contains("\nsignature: '"));
    assert!(manifest.contains(&format!("\nkeyId: '{}'", world.key.release_key().id)));
    assert_eq!(
        world.stored(&installer_name(VERSION)),
        "the installer the run built"
    );
    let asked = world.asked.borrow().clone().unwrap();
    assert!(asked.contains("version: \"1.2.3\""));
    assert!(asked.contains(RUN_URL));
    assert!(asked.contains(world.key.release_key().id));
    world.end();
}

#[test]
fn an_answer_other_than_the_version_leaves_the_draft_and_the_next_run_publishes_it_unsigned_again()
{
    let world = world("resume");
    assert_eq!(world.go("first", false).unwrap(), Outcome::LeftAsDraft);
    assert!(!world.did("publish"));
    assert!(
        world
            .hub
            .listed
            .borrow()
            .iter()
            .any(|release| release.tag_name == TAG && release.is_draft)
    );
    let signed_once = world.stored(MANIFEST_NAME);
    world.hub.calls.borrow_mut().clear();
    assert_eq!(world.go("second", true).unwrap(), Outcome::Published);
    assert_eq!(world.signs.get(), 1);
    assert_eq!(
        world.calls(),
        [
            "runs",
            "log 7",
            "releases",
            "assets v1.2.3",
            "download_release v1.2.3",
            "releases",
            "assets v1.2.3",
            "download_release v1.2.3",
            "publish v1.2.3",
            "releases",
            "assets v1.2.3",
            "download_release v1.2.3",
        ]
    );
    assert_eq!(world.stored(MANIFEST_NAME), signed_once);
    world.end();
}

#[test]
fn a_tag_without_a_run_is_refused() {
    let world = world("no-run");
    world.hub.runs.borrow_mut()[0].head_branch = Some("v1.2.2".to_owned());
    assert_eq!(
        refusal(world.go("work", true)),
        "the release workflow has no run for v1.2.3: push the tag and wait for its run"
    );
    assert_eq!(world.calls(), ["runs"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_run_still_going_is_refused() {
    let world = world("running");
    *world.hub.runs.borrow_mut() = vec![Run {
        conclusion: None,
        ..run(7, "in_progress", "", COMMIT)
    }];
    assert!(refusal(world.go("work", true)).contains("has not finished"));
    assert_eq!(world.calls(), ["runs"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn the_newest_run_of_the_tag_counts_and_a_failed_one_is_refused() {
    let world = world("failed");
    *world.hub.runs.borrow_mut() = vec![
        run(7, "completed", "success", COMMIT),
        run(9, "completed", "failure", COMMIT),
        run(8, "completed", "success", COMMIT),
    ];
    let refused = refusal(world.go("work", true));
    assert!(refused.contains("did not pass"));
    assert!(refused.contains("runs/9"));
    assert_eq!(world.calls(), ["runs"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_run_that_built_another_commit_than_the_local_tag_is_refused() {
    let world = world("other-commit");
    *world.hub.runs.borrow_mut() = vec![run(
        7,
        "completed",
        "success",
        "2222222222222222222222222222222222222222",
    )];
    assert!(refusal(world.go("work", true)).contains(
        "built commit 2222222222222222222222222222222222222222, but the tag in this checkout is on 1111111111111111111111111111111111111111"
    ));
    assert_eq!(world.calls(), ["runs"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_log_without_exactly_one_build_line_for_this_version_is_refused() {
    let world = world("log");
    let installer = world.hub.artifact.join(installer_name(VERSION));
    let real = built_line(&installer);
    let at = real.find("SHA-512 ").unwrap() + "SHA-512 ".len();
    let mut other = real.clone().into_bytes();
    other[at] = if other[at] == b'A' { b'B' } else { b'A' };
    let other = String::from_utf8(other).unwrap();
    let another_version = real.replace("1.2.3", "1.2.4");
    for lines in [
        vec![],
        vec![real.clone(), real.clone()],
        vec![real.clone(), other],
        vec![another_version],
        vec![real.replace(" bytes", "bytes")],
    ] {
        *world.hub.log.borrow_mut() = log_with(&lines);
        world.hub.calls.borrow_mut().clear();
        assert_eq!(
            refusal(world.go(&format!("work-{}", lines.len()), true)),
            "the run's log does not hold exactly one `Built installer: OneLaunch-1.2.3-setup.exe` line; nothing was downloaded",
            "{lines:?}"
        );
        assert_eq!(world.calls(), ["runs", "log 7"]);
        fs::remove_dir(world.dir.join(format!("work-{}", lines.len()))).unwrap();
    }
    world.nothing_left_github();
    world.end();
}

#[test]
fn the_build_line_is_read_as_the_run_log_carries_it() {
    let sha512 = format!("{}==", "a".repeat(86));
    let line = format!(
        "release\tBuild the installer\t2026-11-29T02:29:47.0773039Z {}\r\n",
        feed::built_line("OneLaunch-1.0.0-beta.4-setup.exe", 8_315_428, &sha512)
    );
    assert_eq!(
        built_in_log(&line, "1.0.0-beta.4").unwrap(),
        Built {
            size: 8_315_428,
            sha512
        }
    );
    assert!(built_in_log(&line, "1x0.0-beta.4").is_err());
}

#[test]
fn an_attached_installer_that_is_not_the_one_in_the_log_is_never_signed() {
    let world = world("swapped-artifact");
    build(
        &world.hub.artifact,
        "another installer, with a manifest that fits it",
    );
    let refused = refusal(world.go("work", true));
    assert!(refused.starts_with("this is not the installer the build made"));
    assert!(world.did("download_run"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn an_attachment_with_a_file_too_many_is_refused() {
    let world = world("extra-artifact");
    fs::write(world.hub.artifact.join("extra.exe"), "x").unwrap();
    assert!(refusal(world.go("work", true)).contains("not exactly"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_release_at_or_below_the_latest_published_one_is_refused_before_anything_is_downloaded() {
    for (latest, published) in [("v2.0.0", "2.0.0"), ("1.2.3", "1.2.3")] {
        let world = world("not-above");
        *world.hub.listed.borrow_mut() = vec![listed(latest, false, true)];
        assert!(
            refusal(world.go("work", true))
                .contains(&format!("is not above the published {published}"))
        );
        assert_eq!(world.calls(), ["runs", "log 7", "releases"]);
        world.nothing_left_github();
        world.end();
    }
}

#[test]
fn a_repository_without_a_latest_release_is_refused() {
    let world = world("no-latest");
    *world.hub.listed.borrow_mut() = vec![listed("v1.2.2", true, false)];
    assert!(refusal(world.go("work", true)).contains("has no published release"));
    assert_eq!(world.calls(), ["runs", "log 7", "releases"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_version_already_published_is_never_signed_or_uploaded_again() {
    let world = world("published");
    *world.hub.listed.borrow_mut() = vec![listed(TAG, false, true)];
    assert!(refusal(world.go("work", true)).starts_with("1.2.3 is already published"));
    assert_eq!(world.calls(), ["runs", "log 7", "releases"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn two_releases_for_the_tag_are_refused() {
    let world = world("two");
    world
        .hub
        .listed
        .borrow_mut()
        .extend([listed(TAG, true, false), listed(TAG, true, false)]);
    assert!(refusal(world.go("work", true)).contains("more than one release for v1.2.3"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_draft_with_a_trusted_signature_over_another_installer_is_not_published() {
    let world = world("other-draft");
    let other = signed_folder(
        &world.dir.join("other"),
        "an installer no run built",
        &world.key,
    );
    world.put_draft(&other);
    let refused = refusal(world.go("work", true));
    assert!(refused.contains("holds an installer that is not the one the run built"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_draft_with_an_unsigned_manifest_is_not_published() {
    let world = world("unsigned-draft");
    world.put_draft(&world.hub.artifact);
    assert!(refusal(world.go("work", true)).contains("latest.yml is refused (unsigned)"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_draft_signed_by_a_key_the_app_does_not_trust_is_not_published() {
    let world = world("untrusted-draft");
    let stranger = TestKey::new(9);
    let other = signed_folder(
        &world.dir.join("other"),
        "the installer the run built",
        &stranger,
    );
    world.put_draft(&other);
    assert!(refusal(world.go("work", true)).contains("latest.yml is refused"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_draft_with_a_file_too_many_is_not_published() {
    let world = world("extra-draft");
    let good = signed_folder(
        &world.dir.join("good"),
        "the installer the run built",
        &world.key,
    );
    fs::write(good.join("extra.exe"), "x").unwrap();
    world.put_draft(&good);
    assert!(refusal(world.go("work", true)).contains("not exactly"));
    assert!(!world.did("download_release"));
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_release_github_does_not_name_the_latest_after_publishing_is_an_error() {
    let world = world("not-latest");
    world.hub.named_latest.set(false);
    assert!(
        refusal(world.go("work", true)).contains("does not list it as the latest full release")
    );
    assert!(world.did("publish"));
    world.end();
}

#[test]
fn files_changed_at_the_moment_of_publishing_are_found_and_named_loudly() {
    let world = world("swap-at-publish");
    let other = signed_folder(
        &world.dir.join("other"),
        "an installer no run built",
        &world.key,
    );
    *world.hub.swap_at_publish.borrow_mut() = Some(other);
    let refused = refusal(world.go("work", true));
    assert!(refused.starts_with("v1.2.3 is PUBLISHED and does not check out"));
    assert!(refused.contains("not the one the run built"));
    world.end();
}

static ENTRY: Release = Release {
    version: "9.9.9",
    date: "2026-01-01",
    intro: Some("Intro."),
    image: None,
    sections: &[
        Section {
            heading: "New",
            tone: None,
            items: &[
                Item {
                    lead: "A lead.",
                    detail: Some("A detail."),
                },
                Item {
                    lead: "Bare.",
                    detail: None,
                },
            ],
        },
        Section {
            heading: "Fixed",
            tone: None,
            items: &[Item {
                lead: "One.",
                detail: None,
            }],
        },
    ],
};

#[test]
fn the_notes_are_the_whats_new_entry_as_markdown() {
    assert_eq!(
        notes_of(&ENTRY),
        "Intro.\n\n## New\n\n- **A lead.** A detail.\n- **Bare.**\n\n## Fixed\n\n- **One.**\n"
    );
    let shipped = notes_for("1.0.0-beta.4").unwrap();
    assert!(shipped.starts_with("One Launch has been rebuilt as a native Windows app."));
    assert!(shipped.contains(
        "\n\n## New Features\n\n- **Play a recent game with one click.** A game in the Recent strip"
    ));
}

#[test]
fn a_version_without_a_whats_new_entry_has_no_notes() {
    assert!(refusal(notes_for("0.0.1")).starts_with("What's New has no entry for 0.0.1"));
}

#[test]
fn the_release_goes_where_the_app_looks_and_reads_what_the_workflow_attaches() {
    let feed = workspace::read("crates/ol-platform-api/src/update_http.rs").unwrap();
    assert!(feed.contains(&format!(
        "pub const FEED_REPOSITORY: &str = \"/{REPOSITORY}\";"
    )));
    let workflow = workspace::read(&format!(".github/workflows/{WORKFLOW}")).unwrap();
    assert!(workflow.contains("name: OneLaunch-${{ github.ref_name }}"));
    assert!(workflow.contains("tags: ['v*']"));
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn the_three_paths_come_from_the_flags_first_and_the_environment_otherwise() {
    let dir = scratch("publish-paths");
    let file = |name: &str| {
        let path = dir.join(name);
        fs::write(&path, b"stand-in").unwrap();
        path.display().to_string()
    };
    let (key, openssl, gh, other) = (
        file("key.pem"),
        file("openssl.exe"),
        file("gh.exe"),
        file("other-gh.exe"),
    );
    let env = |name: &str| match name {
        "ONELAUNCH_RELEASE_KEY" => Some(key.clone()),
        "ONELAUNCH_RELEASE_OPENSSL" => Some(openssl.clone()),
        "ONELAUNCH_RELEASE_GH" => Some(gh.clone()),
        _ => None,
    };
    let none = |_: &str| -> Option<String> { None };
    let from_env = paths(&[], &env).unwrap();
    assert_eq!(from_env.key, PathBuf::from(&key));
    assert_eq!(from_env.openssl, PathBuf::from(&openssl));
    assert_eq!(from_env.gh, PathBuf::from(&gh));
    assert!(from_env.notes.is_none());
    let flagged = paths(&args(&["--gh", &other, "--notes=notes.md"]), &env).unwrap();
    assert_eq!(flagged.gh, PathBuf::from(&other));
    assert_eq!(flagged.notes, Some(PathBuf::from("notes.md")));
    assert!(refusal(paths(&[], &none)).starts_with("no --key and no ONELAUNCH_RELEASE_KEY"));
    assert!(
        refusal(paths(&args(&["--gh", "gh"]), &env)).starts_with("--gh is gh: give the full path")
    );
    assert!(
        refusal(paths(&args(&["--openssl", "openssl"]), &env)).starts_with("--openssl is openssl")
    );
    let missing = dir.join("missing.pem").display().to_string();
    assert!(
        refusal(paths(&args(&["--key", &missing]), &env)).starts_with("there is no key file at")
    );
    assert_eq!(refusal(paths(&args(&["--publish"]), &env)), USAGE);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_gh_prints_is_read() {
    let runs: Vec<Run> = serde_json::from_str(
        r#"[{"conclusion":"success","databaseId":46215348126,"headBranch":"v1.0.0-beta.4","headSha":"1111111111111111111111111111111111111111","status":"completed","url":"https://github.com/rjf2016/one-launch/actions/runs/46215348126"},{"conclusion":"","databaseId":3,"headBranch":null,"headSha":"2222222222222222222222222222222222222222","status":"queued","url":"https://github.com/rjf2016/one-launch/actions/runs/3"}]"#,
    )
    .unwrap();
    assert_eq!(runs[0].database_id, 46_215_348_126);
    assert_eq!(runs[0].head_branch.as_deref(), Some("v1.0.0-beta.4"));
    assert_eq!(runs[1].head_branch, None);
    let picked = pick_run(
        runs,
        "v1.0.0-beta.4",
        "1111111111111111111111111111111111111111",
    )
    .unwrap();
    assert_eq!(picked.database_id, 46_215_348_126);
    let releases: Vec<Listed> = serde_json::from_str(
        r#"[{"isDraft":true,"isLatest":false,"isPrerelease":false,"tagName":"v1.0.0-beta.5"},{"isDraft":false,"isLatest":true,"isPrerelease":false,"tagName":"v1.0.0-beta.4"}]"#,
    )
    .unwrap();
    assert_eq!(releases[0], listed("v1.0.0-beta.5", true, false));
    assert_eq!(releases[1], listed("v1.0.0-beta.4", false, true));
    let assets: Assets = serde_json::from_str(
        r#"{"assets":[{"name":"latest.yml","size":512,"url":"https://github.example/a"},{"name":"OneLaunch-1.0.0-beta.5-setup.exe","size":8315428}]}"#,
    )
    .unwrap();
    assert_eq!(
        assets
            .assets
            .into_iter()
            .map(|asset| asset.name)
            .collect::<Vec<_>>(),
        ["latest.yml", "OneLaunch-1.0.0-beta.5-setup.exe"]
    );
}

#[test]
fn a_full_release_above_the_candidate_that_github_does_not_name_the_latest_is_refused() {
    let world = world("higher-not-latest");
    world
        .hub
        .listed
        .borrow_mut()
        .push(listed("v2.0.0", false, false));
    assert!(refusal(world.go("work", true)).contains("1.2.3 is not above v2.0.0"));
    assert_eq!(world.calls(), ["runs", "log 7", "releases"]);
    world.nothing_left_github();
    world.end();
}

#[test]
fn a_higher_release_published_while_the_owner_is_asked_stops_the_publishing() {
    let world = world("higher-while-asked");
    *world.while_asked.borrow_mut() = Some(Box::new(|hub| {
        let mut listed_now = hub.listed.borrow_mut();
        listed_now[0].is_latest = false;
        listed_now.push(listed("v2.0.0", false, true));
    }));
    assert!(refusal(world.go("work", true)).contains("is not above the published 2.0.0"));
    assert!(!world.did("publish"));
    world.end();
}

#[test]
fn a_draft_changed_while_the_owner_is_asked_is_not_published() {
    let world = world("swap-while-asked");
    let other = signed_folder(
        &world.dir.join("other"),
        "an installer no run built",
        &world.key,
    );
    let store = world.hub.store.join(TAG);
    *world.while_asked.borrow_mut() = Some(Box::new(move |_| copy_all(&other, &store)));
    assert!(refusal(world.go("work", true)).contains("not the one the run built"));
    assert!(!world.did("publish"));
    world.end();
}

#[test]
fn a_draft_removed_while_the_owner_is_asked_is_not_published() {
    let world = world("gone-while-asked");
    *world.while_asked.borrow_mut() = Some(Box::new(|hub| {
        hub.listed
            .borrow_mut()
            .retain(|release| release.tag_name != TAG);
    }));
    assert_eq!(
        refusal(world.go("work", true)),
        "the draft of v1.2.3 is gone from rjf2016/one-launch; nothing was published"
    );
    assert!(!world.did("publish"));
    world.end();
}

#[test]
fn a_higher_release_that_appears_at_the_moment_of_publishing_is_named_loudly() {
    let world = world("higher-at-publish");
    world.hub.higher_at_publish.set(true);
    let refused = refusal(world.go("work", true));
    assert!(refused.starts_with("v1.2.3 is PUBLISHED and named the latest"));
    assert!(refused.contains("the higher release v3.0.0"));
    world.end();
}
