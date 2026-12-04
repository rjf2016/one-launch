#![forbid(unsafe_code)]

// The backend's launcher commands on fake launchers: what each answers, and what each refuses.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use futures_lite::future::block_on;
use ol_api::launchers::{
    BattlenetMachine, BattlenetTiming, EpicMachine, EpicTiming, Launchers, NewAccount, Secret,
    SteamTiming,
};
use ol_api::{ApiError, Backend, StartLaunch};
use ol_model::{JobState, JobStepStatus, LaunchJob, LauncherId, SettingKey, Settings};
use ol_platform_api::LauncherFolders;
use ol_sim::FakeLaunchers;
use ol_testkit::vectors::Vectors;
use ol_testkit::{Scratch, snapshot, testdata};
use ol_vault::FakeVault;
use serde_json::{Value, json};
use time::macros::datetime;

const VERSION: &str = "9.8.7";

struct Fakes {
    scratch: Scratch,
    fake: FakeLaunchers,
    backend: Backend,
    jobs: Receiver<LaunchJob>,
}

impl Fakes {
    fn launchers_dir(&self) -> PathBuf {
        self.scratch.join("launchers")
    }

    fn account(&self, login: &str) -> String {
        block_on(self.backend.accounts())
            .unwrap()
            .into_iter()
            .find(|account| account.launcher == LauncherId::Steam && account.login == login)
            .map(|account| account.id)
            .expect("the scenario seeds this account")
    }

    fn game(&self) -> String {
        let library = block_on(self.backend.library()).unwrap();
        let steam = library
            .games
            .iter()
            .find(|entry| entry.game.launcher == LauncherId::Steam);
        steam.expect("the scan found Steam's game").game.id.clone()
    }

    fn finished(&self) -> LaunchJob {
        loop {
            let job = self
                .jobs
                .recv()
                .expect("the job ends before its observer goes");
            if job.state != JobState::Running {
                return job;
            }
        }
    }

    // The app quits and starts again on the same two folders, with a fake machine built afresh.
    fn restart(self) -> Self {
        self.backend.shut_down();
        start(self.scratch)
    }

    fn seed_password(&self, login: &str) -> String {
        self.fake
            .seed
            .accounts
            .iter()
            .find(|account| account.login == login)
            .and_then(|account| account.password.clone())
            .expect("the scenario gives this account a password")
    }
}

// The scenario all-four laid down in a scratch folder, its Steam accounts seeded, the library not yet scanned.
fn fakes(knobs: Option<&Value>) -> Fakes {
    let scratch = Scratch::new("api-launchers");
    let launchers_dir = scratch.join("launchers");
    ol_sim::lay_down(
        &testdata("fixtures/dev-only/fake-launchers/all-four"),
        &testdata("fixtures/launchers"),
        &launchers_dir,
    )
    .unwrap();
    if let Some(knobs) = knobs {
        ol_sim::write_knobs(&launchers_dir, knobs).unwrap();
    }
    start(scratch)
}

// The app started on a folder that is laid down: a first start, or the next one on what the last left.
fn start(scratch: Scratch) -> Fakes {
    let launchers_dir = scratch.join("launchers");
    let data_dir = scratch.join("data");
    let fake = ol_sim::materialize(
        &launchers_dir,
        &data_dir,
        datetime!(2026-11-06 16:46:23 UTC),
    )
    .unwrap();
    let mut launchers = Launchers::on(fake.platform.clone(), Arc::new(FakeVault));
    launchers.steam_timing = SteamTiming::with(&fake.steam_timing);
    launchers
        .steam_default_dir
        .clone_from(&fake.steam_default_dir);
    launchers.epic = EpicMachine {
        timing: EpicTiming::with(&fake.epic_timing),
        default_dir: fake.epic_default_dir.clone(),
        local_app_data: fake.local_app_data.clone(),
        program_data: fake.program_data.clone(),
    };
    launchers.battlenet = BattlenetMachine {
        timing: BattlenetTiming::with(&fake.battlenet_timing),
        default_dir: fake.battlenet_default_dir.clone(),
        app_data: fake.app_data.clone(),
        local_app_data: fake.local_app_data.clone(),
        program_data: fake.program_data.clone(),
    };
    let (changed, jobs) = channel();
    let changed = Mutex::new(changed);
    let backend = Backend::start_with(
        data_dir,
        VERSION,
        launchers,
        Some(Arc::new(move |job: &LaunchJob| {
            let _ = changed.lock().unwrap().send(job.clone());
        })),
    );
    let fresh = block_on(backend.accounts()).unwrap().is_empty();
    for account in &fake.seed.accounts {
        if fresh && account.launcher == LauncherId::Steam {
            block_on(backend.create_account(NewAccount {
                launcher: account.launcher,
                display_name: account.display_name.clone(),
                login: account.login.clone(),
                launcher_uid: account.launcher_uid.clone(),
                password: account.password.clone().map(Secret::new),
                tags: Vec::new(),
                notes: String::new(),
            }))
            .unwrap();
        }
    }
    Fakes {
        scratch,
        fake,
        backend,
        jobs,
    }
}

fn refusal<T>(answer: Result<T, ApiError>) -> (&'static str, String) {
    let error = answer.err().expect("a refusal");
    (error.code, error.message)
}

fn recorded_steam_game() -> Value {
    let expected: Value =
        serde_json::from_str(&fs::read_to_string(testdata("l2/expected/play-steam.json")).unwrap())
            .unwrap();
    expected["final"]["db"]["tables"]["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|game| game["launcher"] == "steam")
        .unwrap()
        .clone()
}

// The accounts read from the loginusers.vdf the scenario lays down.
fn recorded_login_users() -> Vec<Value> {
    Vectors::load("l1/steam/parseLoginUsers.json")
        .cases
        .iter()
        .find(|case| case.id == "fixture")
        .and_then(ol_testkit::vectors::Case::out)
        .and_then(|out| out.as_array().cloned())
        .expect("the fixture case lists its users")
}

#[test]
fn without_launchers_nothing_is_scanned_and_every_launcher_command_says_so() {
    let scratch = Scratch::with_copy_of("api-launchers", &testdata("fixtures/data-folder"));
    let backend = Backend::start(scratch.path().to_path_buf(), VERSION);
    let before = block_on(backend.library()).unwrap().games.len();
    assert!(block_on(backend.rescan()).unwrap().is_empty());
    assert_eq!(block_on(backend.library()).unwrap().games.len(), before);
    assert_eq!(
        refusal(block_on(backend.remembered_accounts(LauncherId::Steam))).0,
        "NOT_IMPLEMENTED"
    );
    let account = block_on(backend.accounts()).unwrap().remove(0).id;
    let start = StartLaunch {
        account_id: account,
        game_id: None,
        confirm_close: true,
    };
    assert_eq!(
        refusal(block_on(backend.start_launch(start))).0,
        "NOT_IMPLEMENTED"
    );
    backend.shut_down();
}

#[test]
fn the_launchers_on_this_pc_look_in_the_folders_they_are_given_and_in_no_guessed_one() {
    let fakes = fakes(None);
    let folders = LauncherFolders {
        app_data: r"D:\Named\Roaming".to_owned(),
        local_app_data: r"D:\Named\Local".to_owned(),
        program_data: r"D:\Named\ProgramData".to_owned(),
    };
    let launchers = ol_api::launchers::on_this_pc(fakes.fake.platform.clone(), &folders);
    let configs = launchers.configs(&Settings::default(), &fakes.scratch.join("data"));
    assert_eq!(configs.epic.local_app_data, folders.local_app_data);
    assert_eq!(configs.epic.program_data, folders.program_data);
    assert_eq!(configs.battlenet.app_data, folders.app_data);
    assert_eq!(configs.battlenet.local_app_data, folders.local_app_data);
    assert_eq!(configs.battlenet.program_data, folders.program_data);
    assert_eq!(configs.riot.local_app_data, folders.local_app_data);
    assert_eq!(configs.riot.program_data, folders.program_data);
    fakes.backend.shut_down();
}

#[test]
fn a_scan_brings_steams_games_into_the_library_and_a_missing_steam_takes_them_out() {
    let fakes = fakes(None);
    let recorded = recorded_steam_game();
    assert!(block_on(fakes.backend.library()).unwrap().games.is_empty());

    let scanned = block_on(fakes.backend.rescan()).unwrap();
    let scanned_launchers: Vec<LauncherId> = scanned.iter().map(|scan| scan.launcher).collect();
    assert_eq!(scanned_launchers, LauncherId::ALL);
    let steam = &scanned[0];
    assert_eq!(
        (
            steam.launcher,
            steam.added,
            steam.updated,
            steam.removed,
            steam.installed,
            &steam.error
        ),
        (LauncherId::Steam, 1, 0, 0, true, &None)
    );
    let steams_games = || -> Vec<ol_model::Game> {
        let library = block_on(fakes.backend.library()).unwrap();
        let games = library.games.into_iter().map(|entry| entry.game);
        games
            .filter(|game| game.launcher == LauncherId::Steam)
            .collect()
    };
    let found = steams_games();
    assert_eq!(found.len(), 1);
    let game = &found[0];
    assert_eq!(game.name, recorded["name"].as_str().unwrap());
    assert_eq!(
        game.launcher_game_id,
        recorded["launcher_game_id"].as_str().unwrap()
    );
    assert_eq!(game.needs_update, recorded["needs_update"] == 1);
    assert_eq!(
        game.last_played_at.as_deref(),
        recorded["last_played_at"].as_str()
    );
    let id = game.id.clone();

    let again = &block_on(fakes.backend.rescan()).unwrap()[0];
    assert_eq!((again.added, again.updated, again.removed), (0, 1, 0));
    assert_eq!(steams_games()[0].id, id);

    let from_files = block_on(fakes.backend.installed_games(LauncherId::Steam)).unwrap();
    assert_eq!(from_files.len(), 1);
    assert_eq!(from_files[0].launcher_game_id, game.launcher_game_id);

    fs::remove_file(fakes.launchers_dir().join("steam").join("steam.exe")).unwrap();
    let gone = &block_on(fakes.backend.rescan()).unwrap()[0];
    assert_eq!(
        (gone.removed, gone.installed, &gone.error),
        (1, false, &None)
    );
    assert!(steams_games().is_empty());
    assert_eq!(
        refusal(block_on(fakes.backend.installed_games(LauncherId::Steam))),
        (
            "NOT_INSTALLED",
            "Steam: steam is not installed on this PC".to_owned()
        )
    );
    fakes.backend.shut_down();
}

#[test]
fn a_library_list_that_cannot_be_read_takes_no_game_out() {
    let fakes = fakes(None);
    let steamapps = fakes.launchers_dir().join("steam").join("steamapps");
    let second = fakes.launchers_dir().join("library2");
    let manifest = "appmanifest_252950.acf";
    fs::create_dir_all(second.join("steamapps").join("common")).unwrap();
    fs::rename(
        steamapps.join(manifest),
        second.join("steamapps").join(manifest),
    )
    .unwrap();
    let vdf_path = |path: &std::path::Path| path.to_str().unwrap().replace('\\', "\\\\");
    let folders = steamapps.join("libraryfolders.vdf");
    fs::write(
        &folders,
        format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            vdf_path(&fakes.launchers_dir().join("steam")),
            vdf_path(&second)
        ),
    )
    .unwrap();
    let scanned = &block_on(fakes.backend.rescan()).unwrap()[0];
    assert_eq!((scanned.added, scanned.error.as_deref()), (1, None));

    fs::write(&folders, "\"libraryfolders\"\n{\n\t\"0\"\n").unwrap();
    let scanned = &block_on(fakes.backend.rescan()).unwrap()[0];
    assert_eq!((scanned.added, scanned.removed), (0, 0));
    assert!(
        scanned
            .error
            .as_deref()
            .is_some_and(|error| error.contains("libraryfolders.vdf"))
    );
    let library = block_on(fakes.backend.library()).unwrap();
    assert!(
        library
            .games
            .iter()
            .any(|entry| entry.game.launcher == LauncherId::Steam && entry.game.installed)
    );
    fakes.backend.shut_down();
}

#[test]
fn the_accounts_steam_remembers_are_listed_and_imported_once() {
    let fakes = fakes(None);
    let recorded = recorded_login_users();
    let remembered = block_on(fakes.backend.remembered_accounts(LauncherId::Steam)).unwrap();
    assert_eq!(remembered.len(), recorded.len());
    assert!(remembered[0].most_recent);
    for user in &recorded {
        let entry = remembered
            .iter()
            .find(|entry| Some(entry.launcher_uid.as_str()) == user["steamId64"].as_str())
            .expect("every remembered account is listed");
        assert_eq!(Some(entry.login.as_str()), user["accountName"].as_str());
        assert_eq!(
            Some(entry.persona_name.as_str()),
            user["personaName"].as_str()
        );
        assert_eq!(Some(entry.most_recent), user["mostRecent"].as_bool());
        assert_eq!(
            Some(entry.remember_password),
            user["rememberPassword"].as_bool()
        );
    }
    let linked = remembered
        .iter()
        .filter(|entry| entry.linked_account_id.is_some())
        .count();
    let seeded = block_on(fakes.backend.accounts()).unwrap().len();
    assert_eq!(linked, seeded);

    let new: Vec<String> = remembered
        .iter()
        .filter(|entry| entry.linked_account_id.is_none())
        .map(|entry| entry.launcher_uid.clone())
        .collect();
    assert!(!new.is_empty());
    let mut keys = new.clone();
    keys.push("no-such-account".to_owned());
    keys.push(new[0].clone());
    let imported = block_on(fakes.backend.import_accounts(LauncherId::Steam, keys)).unwrap();
    assert_eq!(imported.accounts.len(), new.len());
    for account in &imported.accounts {
        let entry = remembered
            .iter()
            .find(|entry| Some(&entry.launcher_uid) == account.launcher_uid.as_ref())
            .unwrap();
        assert!(account.display_name == entry.persona_name);
        assert!(account.login == entry.login);
        assert!(!account.has_secret);
    }
    assert!(
        imported.skipped
            == [(
                "no-such-account".to_owned(),
                "not remembered by the launcher"
            )]
    );
    assert_eq!(
        block_on(fakes.backend.accounts()).unwrap().len(),
        seeded + new.len()
    );

    let again = block_on(
        fakes
            .backend
            .import_accounts(LauncherId::Steam, new.clone()),
    )
    .unwrap();
    assert!(again.accounts.is_empty());
    assert!(
        again
            .skipped
            .iter()
            .all(|(_, reason)| *reason == "already in One Launch")
    );
    assert_eq!(again.skipped.len(), new.len());
    fakes.backend.shut_down();
}

#[test]
fn a_switch_that_would_close_steam_asks_first_and_preview_mode_refuses_any() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    block_on(fakes.backend.rescan()).unwrap();
    let start = |confirm_close| StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: Some(fakes.game()),
        confirm_close,
    };

    let preflight = block_on(
        fakes
            .backend
            .launch_preflight(&fakes.account("user_3"), Some(&fakes.game())),
    )
    .unwrap();
    assert!(
        preflight.launcher_running && preflight.needs_confirmation && !preflight.already_active
    );
    assert_eq!(
        preflight.close_message.as_deref(),
        Some("Steam is running. Switching closes it.")
    );
    assert_eq!(
        refusal(block_on(fakes.backend.start_launch(start(false)))),
        (
            "CONFIRM_REQUIRED",
            "Steam: Steam is running. Switching closes it.".to_owned()
        )
    );

    block_on(
        fakes
            .backend
            .set_setting(SettingKey::DryRun, "true".to_owned()),
    )
    .unwrap();
    assert_eq!(
        refusal(block_on(fakes.backend.start_launch(start(true)))).0,
        "DRY_RUN"
    );
    assert!(
        fakes.fake.log.snapshot().is_empty(),
        "a refusal touches nothing"
    );
    assert_eq!(
        refusal(fakes.backend.launch_status("no-such-job")).0,
        "NOT_FOUND"
    );
    fakes.backend.shut_down();
}

#[test]
fn a_process_list_that_cannot_be_read_stops_a_switch_that_would_close_steam_and_touches_nothing() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    block_on(fakes.backend.rescan()).unwrap();
    let installed = block_on(fakes.backend.installed_games(LauncherId::Steam)).unwrap();
    let game = &installed[0];
    fakes
        .fake
        .processes
        .add_to_table("Game.exe", &format!("{}\\Game.exe", game.install_path));
    let (account, game_id) = (fakes.account("user_3"), fakes.game());
    let start = StartLaunch {
        account_id: account.clone(),
        game_id: Some(game_id.clone()),
        confirm_close: false,
    };

    fakes.fake.processes.fail_listings(true);
    let unread = (
        "ADAPTER_FAILED",
        "Steam: The process list could not be read (access denied)".to_owned(),
    );
    assert_eq!(
        refusal(block_on(
            fakes.backend.launch_preflight(&account, Some(&game_id))
        )),
        unread
    );
    assert_eq!(refusal(block_on(fakes.backend.start_launch(start))), unread);
    assert!(
        fakes.fake.log.snapshot().is_empty(),
        "a refusal touches nothing"
    );

    fakes.fake.processes.fail_listings(false);
    let preflight = block_on(fakes.backend.launch_preflight(&account, Some(&game_id))).unwrap();
    assert_eq!(
        preflight.close_message,
        Some(format!(
            "Steam is running {}. Switching closes Steam and the game; unsaved progress in the game is lost.",
            game.name
        ))
    );
    fakes.backend.shut_down();
}

#[test]
fn a_first_sign_in_as_another_account_steam_knows_is_not_taken_for_the_account() {
    let other = recorded_login_users()
        .iter()
        .find(|user| user["accountName"] == "user_2")
        .and_then(|user| user["steamId64"].as_str())
        .and_then(|id| id.parse::<u64>().ok())
        // The account id Steam keeps in ActiveUser is the low half of the SteamID64.
        .map(|id| id & 0xffff_ffff)
        .unwrap();
    let by_hand = json!({ "knobs": { "steam": { "signInWhenAskedMs": 500, "signInAs": other } } });
    let fakes = fakes(Some(&by_hand));
    let account = block_on(fakes.backend.create_account(NewAccount {
        launcher: LauncherId::Steam,
        display_name: "Newcomer".to_owned(),
        login: "new_user".to_owned(),
        launcher_uid: None,
        password: None,
        tags: Vec::new(),
        notes: String::new(),
    }))
    .unwrap();
    let start = StartLaunch {
        account_id: account.id,
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(start)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(
        job.error.as_deref(),
        Some("Steam signed in as user_2 instead of new_user.")
    );
    fakes.backend.shut_down();
}

#[test]
fn a_stored_password_goes_to_steams_command_line_and_nowhere_else() {
    let expired = json!({ "knobs": { "steam": { "expiredSessions": ["user_3"] } } });
    let fakes = fakes(Some(&expired));
    block_on(fakes.backend.rescan()).unwrap();
    block_on(
        fakes
            .backend
            .set_setting(SettingKey::SteamAutoLogin, "true".to_owned()),
    )
    .unwrap();
    let password = fakes.seed_password("user_3");
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    fakes
        .fake
        .processes
        .on_start(move |_, args| sink.lock().unwrap().push(args.to_vec()));

    let start = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: Some(fakes.game()),
        confirm_close: false,
    };
    let started = block_on(fakes.backend.start_launch(start)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.id, started.id);
    assert!(job.state == JobState::Done, "{:?}", job.error);
    assert!(!job.game_seen && job.hand_off.is_none());
    let launch = job.steps.iter().find(|step| step.id == "launch").unwrap();
    assert!(
        launch.status == JobStepStatus::Done
            && launch.detail.starts_with("Sent steam://rungameid/")
    );
    let login = job.steps.iter().find(|step| step.id == "login").unwrap();
    assert!(login.status == JobStepStatus::Done && login.detail == "Steam started with -login.");
    assert_eq!(
        fakes.backend.launch_status(&job.id).unwrap().state,
        JobState::Done
    );

    let logins: Vec<Vec<String>> = heard
        .lock()
        .unwrap()
        .iter()
        .filter(|args| args.first().map(String::as_str) == Some("-login"))
        .cloned()
        .collect();
    assert_eq!(logins.len(), 1);
    assert!(logins[0][1..] == ["user_3".to_owned(), password.clone()]);
    let logged = serde_json::to_string(&fakes.fake.log.snapshot()).unwrap();
    assert!(logged.contains("<password>"));
    assert!(!logged.contains(&password));
    let told: String = job
        .steps
        .iter()
        .map(|step| format!("{} {}", step.title, step.detail))
        .chain(job.error.clone())
        .collect();
    assert!(!told.contains(&password));
    fakes.backend.shut_down();
    for (name, bytes) in snapshot(fakes.scratch.path()) {
        // The scenario is where the made-up password comes from.
        if name.ends_with("scenario.json") {
            continue;
        }
        assert!(
            !String::from_utf8_lossy(&bytes).contains(&password),
            "{name} holds the password"
        );
    }
}

#[test]
fn a_failed_switch_is_not_put_back_under_a_steam_that_will_not_close() {
    let stuck = json!({
        "processes": { "elevated": ["steam.exe"], "shutdownPolls": 100_000 },
        "knobs": { "steam": { "expiredSessions": ["user_3"] } },
        "timing": { "steam": { "shutdownMs": 1000, "killGraceMs": 500 } }
    });
    let fakes = fakes(Some(&stuck));
    block_on(
        fakes
            .backend
            .set_setting(SettingKey::SteamAutoLogin, "true".to_owned()),
    )
    .unwrap();
    let login_users = fakes
        .launchers_dir()
        .join("steam")
        .join("config")
        .join("loginusers.vdf");
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: false,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.restored, Some(false), "{:?}", job.error);
    let written = fs::read(&login_users).unwrap();
    assert!(
        job.error
            .as_deref()
            .is_some_and(|error| error.contains("Windows would not let One Launch close steam.exe"))
    );

    let fakes = fakes.restart();
    let pending = block_on(fakes.backend.recovery())
        .unwrap()
        .expect("the snapshot is offered at the next start");
    assert_eq!(Some(pending.backup_id), job.backup_id);
    assert_eq!(fs::read(&login_users).unwrap(), written);
    fakes.backend.shut_down();
}

#[test]
fn a_snapshot_records_the_registry_as_it_is_when_the_snapshot_is_taken() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    let registry = Arc::clone(&fakes.fake.registry);
    fakes.fake.processes.on_start(move |_, args| {
        if args.iter().any(|arg| arg == "-shutdown") {
            registry.seed(
                r"HKCU\Software\Valve\Steam\AutoLoginUser",
                ol_platform_fake::RegistryValue::Text("user_4".to_owned()),
            );
        }
    });
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    let backup_id = job.backup_id.expect("the switch took a snapshot");
    fakes.fake.processes.set_running("steam.exe", false);
    let restored = block_on(fakes.backend.restore_backup(LauncherId::Steam, &backup_id)).unwrap();
    assert!(
        restored
            .registry
            .contains(&"AutoLoginUser = user_4".to_owned()),
        "{:?}",
        restored.registry
    );
    fakes.backend.shut_down();
}

#[test]
fn a_switch_the_last_run_did_not_finish_is_offered_and_put_back() {
    let fakes = fakes(None);
    block_on(fakes.backend.rescan()).unwrap();
    let login_users = fakes
        .launchers_dir()
        .join("steam")
        .join("config")
        .join("loginusers.vdf");
    let before = fs::read(&login_users).unwrap();
    let account = fakes.account("user_3");
    let switch = StartLaunch {
        account_id: account.clone(),
        game_id: None,
        confirm_close: false,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    let backup_id = job.backup_id.expect("the switch took a snapshot");
    assert_ne!(fs::read(&login_users).unwrap(), before);
    assert!(block_on(fakes.backend.recovery()).unwrap().is_none());
    assert_eq!(
        refusal(block_on(fakes.backend.restore_recovery())).0,
        "NOT_FOUND"
    );

    // What a crash during the sign-in leaves: the journal of the fixtures, naming this run's account and snapshot.
    let mut journal: Value = serde_json::from_str(
        &fs::read_to_string(testdata("fixtures/journal/switch-signing-in.json")).unwrap(),
    )
    .unwrap();
    journal["accountId"] = account.into();
    journal["backupId"] = backup_id.clone().into();
    let data_dir = fakes.scratch.join("data");
    let journal_file = data_dir.join("switch.json");

    let fakes = fakes.restart();
    fakes.backend.shut_down();
    fs::write(&journal_file, journal.to_string()).unwrap();
    let fakes = start(fakes.scratch);

    let pending = block_on(fakes.backend.recovery())
        .unwrap()
        .expect("a recovery");
    assert!(pending.backup_id == backup_id && pending.snapshot_available);
    assert_eq!(pending.phase, ol_model::RecoveryPhase::SigningIn);
    assert_eq!(pending.launcher, LauncherId::Steam);
    assert!(pending.account_name.is_some());

    let restored = block_on(fakes.backend.restore_recovery()).unwrap();
    assert!(restored.id == backup_id);
    assert_eq!(restored.files.len(), 1);
    assert!(
        restored.registry
            == [
                "AutoLoginUser = user_1".to_owned(),
                "RememberPassword (removed)".to_owned()
            ]
    );
    assert_eq!(fs::read(&login_users).unwrap(), before);
    assert!(block_on(fakes.backend.recovery()).unwrap().is_none());
    assert!(!journal_file.exists());
    assert_eq!(
        block_on(fakes.backend.backups(LauncherId::Steam))
            .unwrap()
            .len(),
        2
    );

    fs::write(&journal_file, journal.to_string()).unwrap();
    let fakes = fakes.restart();
    assert!(block_on(fakes.backend.recovery()).unwrap().is_some());
    block_on(fakes.backend.dismiss_recovery()).unwrap();
    assert!(block_on(fakes.backend.recovery()).unwrap().is_none());
    assert!(!journal_file.exists());
    fakes.backend.shut_down();
}

const NOT_UTF8: &str = "loginusers.vdf holds bytes that are not UTF-8 text; One Launch will not rewrite it. Start Steam by hand and close it, so that it writes the file again, then try again.";

#[test]
fn a_login_users_file_that_is_not_utf8_text_is_refused_before_steam_is_closed() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    let login_users = fakes
        .launchers_dir()
        .join("steam")
        .join("config")
        .join("loginusers.vdf");
    let mut bytes = fs::read(&login_users).unwrap();
    let persona = b"Persona One";
    let at = bytes
        .windows(persona.len())
        .position(|window| window == persona)
        .unwrap();
    bytes.insert(at + 1, 0xff);
    fs::write(&login_users, &bytes).unwrap();
    let account = fakes.account("user_3");

    let preflight = block_on(fakes.backend.launch_preflight(&account, None)).unwrap();
    assert_eq!(preflight.blocked.as_deref(), Some(NOT_UTF8));
    assert!(!preflight.plan.executable);
    let switch = StartLaunch {
        account_id: account,
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.error, Some(format!("Steam: {NOT_UTF8}")));
    assert!(job.backup_id.is_none());
    assert!(
        fakes.fake.log.snapshot().is_empty(),
        "a refusal touches nothing"
    );
    assert_eq!(fs::read(&login_users).unwrap(), bytes);
    fakes.backend.shut_down();
}

fn unclear_value(name: &str, kind: &str) -> String {
    format!(
        r"HKCU\Software\Valve\Steam\{name} is in the registry with a type other than {kind}. One Launch does not switch accounts or restore a snapshot while it is: it could not put the value back as it was."
    )
}

#[test]
fn a_steam_registry_value_of_another_type_refuses_the_switch_before_steam_is_closed() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    for (name, kind) in [
        ("AutoLoginUser", "REG_SZ"),
        ("RememberPassword", "REG_DWORD"),
    ] {
        let fakes = fakes(Some(&running));
        let path = format!(r"HKCU\Software\Valve\Steam\{name}");
        fakes.fake.registry.seed_other_kind(&path);
        let account = fakes.account("user_3");
        let preflight = block_on(fakes.backend.launch_preflight(&account, None)).unwrap();
        assert_eq!(
            preflight.blocked.as_deref(),
            Some(unclear_value(name, kind).as_str())
        );
        let switch = StartLaunch {
            account_id: account,
            game_id: None,
            confirm_close: true,
        };
        block_on(fakes.backend.start_launch(switch)).unwrap();
        let job = fakes.finished();
        assert_eq!(job.state, JobState::Failed);
        assert_eq!(
            job.error,
            Some(format!("Steam: {}", unclear_value(name, kind)))
        );
        assert!(
            fakes.fake.log.snapshot().is_empty(),
            "a refusal touches nothing"
        );
        assert_eq!(
            ol_platform_api::RegistryReader::kind_of(
                fakes.fake.registry.as_ref(),
                ol_platform_api::Hive::Hkcu,
                r"Software\Valve\Steam",
                name
            )
            .unwrap(),
            Some(ol_platform_api::RegistryKind::Other)
        );
        fakes.backend.shut_down();
    }
}

#[test]
fn a_restore_over_a_steam_registry_value_of_another_type_is_refused() {
    let fakes = fakes(None);
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: false,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    let backup_id = job.backup_id.expect("the switch took a snapshot");
    fakes.fake.processes.set_running("steam.exe", false);
    fakes
        .fake
        .registry
        .seed_other_kind(r"HKCU\Software\Valve\Steam\RememberPassword");
    let before = fakes.fake.log.snapshot().len();
    let (code, message) = refusal(block_on(
        fakes.backend.restore_backup(LauncherId::Steam, &backup_id),
    ));
    assert_eq!(code, "SWITCH_BLOCKED");
    assert_eq!(
        message,
        format!("Steam: {}", unclear_value("RememberPassword", "REG_DWORD"))
    );
    assert_eq!(
        fakes.fake.log.snapshot().len(),
        before,
        "nothing was written"
    );
    assert_eq!(
        block_on(fakes.backend.backups(LauncherId::Steam))
            .unwrap()
            .len(),
        1
    );
    fakes.backend.shut_down();
}

#[test]
fn a_steam_registry_value_steam_leaves_of_another_type_as_it_exits_stops_the_switch_before_any_write()
 {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    let registry = Arc::clone(&fakes.fake.registry);
    fakes.fake.processes.on_start(move |_, args| {
        if args.iter().any(|arg| arg == "-shutdown") {
            registry.seed_other_kind(r"HKCU\Software\Valve\Steam\AutoLoginUser");
        }
    });
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.error, Some(unclear_value("AutoLoginUser", "REG_SZ")));
    assert_eq!(job.restored, None);
    let wrote = fakes.fake.log.snapshot().iter().any(|event| {
        event["op"]
            .as_str()
            .is_some_and(|op| op.starts_with("reg.") || op == "file.write")
    });
    assert!(!wrote, "nothing of Steam's was written");
    fakes.backend.shut_down();
}

const JOURNAL_UNWRITTEN: &str = "One Launch could not write its record of this switch (switch.json in the data folder), so it stopped before changing anything.";

#[test]
fn a_switch_whose_journal_cannot_be_written_stops_before_it_closes_steam() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    let journal = fakes.scratch.join("data").join("switch.json");
    fs::create_dir_all(&journal).unwrap();
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.error.as_deref(), Some(JOURNAL_UNWRITTEN));
    assert!(
        fakes.fake.log.snapshot().is_empty(),
        "Steam was not closed and nothing was written"
    );
    fakes.backend.shut_down();
}

#[test]
fn a_snapshot_the_journal_cannot_name_stops_the_switch_before_its_first_write() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    let login_users = fakes
        .launchers_dir()
        .join("steam")
        .join("config")
        .join("loginusers.vdf");
    let before = fs::read(&login_users).unwrap();
    let journal = fakes.scratch.join("data").join("switch.json");
    fakes.fake.processes.on_start(move |_, args| {
        if args.iter().any(|arg| arg == "-shutdown") {
            let _ = fs::remove_file(&journal);
            fs::create_dir_all(&journal).unwrap();
        }
    });
    let switch = StartLaunch {
        account_id: fakes.account("user_3"),
        game_id: None,
        confirm_close: true,
    };
    block_on(fakes.backend.start_launch(switch)).unwrap();
    let job = fakes.finished();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.error.as_deref(), Some(JOURNAL_UNWRITTEN));
    assert_eq!(job.restored, None);
    let wrote = fakes.fake.log.snapshot().iter().any(|event| {
        let into_backups = event["path"]
            .as_str()
            .is_some_and(|path| path.contains(r"\data\backups\"));
        event["op"]
            .as_str()
            .is_some_and(|op| op.starts_with("reg.") || (op == "file.write" && !into_backups))
    });
    assert!(!wrote, "nothing of Steam's was written");
    assert_eq!(fs::read(&login_users).unwrap(), before);
    fakes.backend.shut_down();
}

const RECOVERY_PENDING: &str = "The last switch was interrupted before it finished. Restore its snapshot or leave things as they are, in the question One Launch asked at start, before you switch again.";

#[test]
fn no_switch_starts_while_an_interrupted_one_waits_for_its_recovery() {
    let fakes = fakes(None);
    block_on(fakes.backend.rescan()).unwrap();
    let account = fakes.account("user_3");
    let switch = |game_id: Option<String>| StartLaunch {
        account_id: account.clone(),
        game_id,
        confirm_close: false,
    };
    block_on(fakes.backend.start_launch(switch(None))).unwrap();
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    let mut journal: Value = serde_json::from_str(
        &fs::read_to_string(testdata("fixtures/journal/switch-signing-in.json")).unwrap(),
    )
    .unwrap();
    journal["accountId"] = account.clone().into();
    journal["backupId"] = job.backup_id.clone().unwrap().into();
    let journal_file = fakes.scratch.join("data").join("switch.json");
    fakes.backend.shut_down();
    fs::write(&journal_file, journal.to_string()).unwrap();
    let fakes = start(fakes.scratch);
    assert!(block_on(fakes.backend.recovery()).unwrap().is_some());

    let game = fakes.game();
    let preflight = block_on(fakes.backend.launch_preflight(&account, Some(&game))).unwrap();
    assert_eq!(preflight.blocked.as_deref(), Some(RECOVERY_PENDING));
    assert_eq!(
        refusal(block_on(
            fakes.backend.start_launch(switch(Some(game.clone())))
        )),
        ("RECOVERY_PENDING", RECOVERY_PENDING.to_owned())
    );
    assert_eq!(
        refusal(block_on(fakes.backend.start_launch(switch(None)))).0,
        "RECOVERY_PENDING"
    );
    assert!(fakes.fake.log.snapshot().is_empty(), "nothing was touched");
    assert_eq!(
        fs::read_to_string(&journal_file).unwrap(),
        journal.to_string()
    );

    block_on(fakes.backend.dismiss_recovery()).unwrap();
    let preflight = block_on(fakes.backend.launch_preflight(&account, Some(&game))).unwrap();
    assert_eq!(preflight.blocked, None);
    block_on(fakes.backend.start_launch(switch(Some(game)))).unwrap();
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    fakes.backend.shut_down();
}

#[test]
fn a_launch_that_switches_nothing_still_starts_while_a_recovery_waits() {
    let running = json!({ "knobs": { "steam": { "runningAs": "user_1" } } });
    let fakes = fakes(Some(&running));
    block_on(fakes.backend.rescan()).unwrap();
    let account = fakes.account("user_1");
    let journal_file = fakes.scratch.join("data").join("switch.json");
    let mut journal: Value = serde_json::from_str(
        &fs::read_to_string(testdata("fixtures/journal/switch-signing-in.json")).unwrap(),
    )
    .unwrap();
    journal["accountId"] = account.clone().into();
    fakes.backend.shut_down();
    fs::write(&journal_file, journal.to_string()).unwrap();
    let fakes = start(fakes.scratch);
    assert!(block_on(fakes.backend.recovery()).unwrap().is_some());
    let game = fakes.game();
    let preflight = block_on(fakes.backend.launch_preflight(&account, Some(&game))).unwrap();
    assert!(preflight.already_active && preflight.launcher_running);
    assert_eq!(preflight.blocked, None);
    let job = block_on(fakes.backend.start_launch(StartLaunch {
        account_id: account,
        game_id: Some(game),
        confirm_close: false,
    }))
    .unwrap();
    assert!(job.direct);
    let job = fakes.finished();
    assert!(job.state == JobState::Done, "{:?}", job.error);
    assert_eq!(
        fs::read_to_string(&journal_file).unwrap(),
        journal.to_string()
    );
    assert!(block_on(fakes.backend.recovery()).unwrap().is_some());
    fakes.backend.shut_down();
}
