// The release feed of a run on fake launchers, answered in this process: GitHub's latest release of One Launch, its `latest.yml` and its installer, as the story the scenario names tells them. The release is the feed's own, `9.9.9`, newer than any copy, and signed by a key made when the feed is made: its private half signs the manifest and is dropped, so it is never stored and never shown. The latest release and both files are answered with the redirects GitHub sends, so a fake run takes the path a real one takes. Nothing here opens a socket.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use ol_platform_api::http::HttpError;
use ol_platform_api::update_http::{
    FEED_HOST, FEED_REPOSITORY, MANIFEST_FILE, UpdateAsk, UpdateRequest,
};
use ol_platform_api::{CancelToken, Clock};
use ol_platform_fake::update_http::{
    FakeAnswer, Part, ScriptedUpdates, file, in_parts, json, redirect, status,
};
use sha2::{Digest, Sha256, Sha512};
use thiserror::Error;

pub const TAG: &str = "v9.9.9";
pub const VERSION: &str = "9.9.9";
pub const INSTALLER_NAME: &str = "OneLaunch-9.9.9-setup.exe";
// The 50 bytes the manifest signs.
pub const INSTALLER: &[u8] = b"placeholder installer bytes, not a real executable";
// As many bytes, and not the signed ones.
pub const TAMPERED: &[u8] = b"placeholder installer bytes, tampered, not signed.";
// How long the installer of `ready` waits between its parts: past the second a percent waits for.
pub const PAUSE: Duration = Duration::from_millis(1200);
// The version `bad-signature` writes over the signed one: greater still, so the check offers it and the signature refuses it.
pub const GREATER: &str = "9.9.10";
const RELEASE_DATE: &str = "2026-11-20T00:00:00.000Z";
const MANIFEST_DOMAIN: &str = "one-launch-update-v1";
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const PART: usize = 10;
const ASSETS_HOST: &str = "release-assets.githubusercontent.com";
const ASSETS_PATH: &str = "/github-production-release-asset/104729/";
const MANIFEST: u32 = 2_871_301;
const SETUP: u32 = 2_871_302;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStory {
    Ready,
    UpToDate,
    Unsigned,
    BadSignature,
    HashMismatch,
    NoManifest,
    Http503,
    Offline,
}

impl UpdateStory {
    pub const ALL: [Self; 8] = [
        Self::Ready,
        Self::UpToDate,
        Self::Unsigned,
        Self::BadSignature,
        Self::HashMismatch,
        Self::NoManifest,
        Self::Http503,
        Self::Offline,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::UpToDate => "up-to-date",
            Self::Unsigned => "unsigned",
            Self::BadSignature => "bad-signature",
            Self::HashMismatch => "hash-mismatch",
            Self::NoManifest => "no-manifest",
            Self::Http503 => "http-503",
            Self::Offline => "offline",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|story| story.name() == name)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("the fake release feed got no random bytes for its key")]
pub struct NoRandomBytes;

pub struct FakeFeed {
    key_id: String,
    spki: String,
    unsigned: String,
    signed: String,
}

impl FakeFeed {
    pub fn new() -> Result<Self, NoRandomBytes> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|_| NoRandomBytes)?;
        let signing = SigningKey::from_bytes(&seed);
        let mut der = ED25519_SPKI_PREFIX.to_vec();
        der.extend(signing.verifying_key().to_bytes());
        let key_id = key_id_of(&der);
        let sha512 = STANDARD.encode(Sha512::digest(INSTALLER));
        let size = INSTALLER.len();
        let unsigned = format!(
            "version: {VERSION}\nfiles:\n  - url: {INSTALLER_NAME}\n    sha512: {sha512}\n    size: {size}\npath: {INSTALLER_NAME}\nsha512: {sha512}\nreleaseDate: '{RELEASE_DATE}'\n"
        );
        let payload = format!("{MANIFEST_DOMAIN}\n{VERSION}\n{INSTALLER_NAME}\n{sha512}\n{size}\n");
        let signature = STANDARD.encode(signing.sign(payload.as_bytes()).to_bytes());
        let signed = format!("{unsigned}signature: '{signature}'\nkeyId: '{key_id}'\n");
        Ok(Self {
            key_id,
            spki: STANDARD.encode(&der),
            unsigned,
            signed,
        })
    }

    // The key the updater is to trust: its id and its SPKI in base64.
    pub fn release_key(&self) -> (String, String) {
        (self.key_id.clone(), self.spki.clone())
    }

    pub fn respond(
        &self,
        story: UpdateStory,
        running: &str,
        clock: &Arc<dyn Clock>,
        request: &UpdateRequest,
    ) -> Result<FakeAnswer, HttpError> {
        match story {
            UpdateStory::Offline => return Err(HttpError::Failed("the connection was refused")),
            UpdateStory::Http503 => return Ok(status(503)),
            _ => {}
        }
        let url = request.url();
        let path = url.path_and_query();
        let on_github = url.host() == FEED_HOST;
        let download = format!("{FEED_REPOSITORY}/releases/download/{TAG}/");
        Ok(match (request.ask(), on_github) {
            (UpdateAsk::LatestRelease, true)
                if path == format!("{FEED_REPOSITORY}/releases/latest") =>
            {
                redirect(
                    302,
                    &format!("https://{FEED_HOST}{FEED_REPOSITORY}/releases/tag/{TAG}"),
                )
            }
            (UpdateAsk::LatestRelease, true)
                if path == format!("{FEED_REPOSITORY}/releases/tag/{TAG}") =>
            {
                json(200, &release())
            }
            (UpdateAsk::Manifest, true) if path == format!("{download}{MANIFEST_FILE}") => {
                if story == UpdateStory::NoManifest {
                    status(404)
                } else {
                    redirect(302, &asset(MANIFEST, MANIFEST_FILE))
                }
            }
            (UpdateAsk::Installer, true) if path == format!("{download}{INSTALLER_NAME}") => {
                redirect(302, &asset(SETUP, INSTALLER_NAME))
            }
            (UpdateAsk::Manifest, false) if is_asset(url.host(), path, MANIFEST) => {
                file(self.manifest(story, running).into_bytes())
            }
            (UpdateAsk::Installer, false) if is_asset(url.host(), path, SETUP) => {
                installer(story, clock)
            }
            _ => status(404),
        })
    }

    fn manifest(&self, story: UpdateStory, running: &str) -> String {
        let version = format!("version: {VERSION}\n");
        match story {
            UpdateStory::UpToDate => {
                self.unsigned
                    .replacen(&version, &format!("version: {running}\n"), 1)
            }
            UpdateStory::Unsigned => self.unsigned.clone(),
            UpdateStory::BadSignature => {
                self.signed
                    .replacen(&version, &format!("version: {GREATER}\n"), 1)
            }
            _ => self.signed.clone(),
        }
    }

    // The feed of a run, for the updater's kit.
    pub fn scripted(
        self: &Arc<Self>,
        story: UpdateStory,
        running: &str,
        clock: Arc<dyn Clock>,
    ) -> ScriptedUpdates {
        let feed = Arc::clone(self);
        let running = running.to_owned();
        ScriptedUpdates::new(move |request| feed.respond(story, &running, &clock, request))
    }
}

fn key_id_of(spki_der: &[u8]) -> String {
    Sha256::digest(spki_der)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn release() -> String {
    serde_json::json!({
        "tag_name": TAG,
        "name": format!("One Launch {VERSION}"),
        "draft": false,
        "prerelease": true,
    })
    .to_string()
}

// Where GitHub hands a release file out: a host of its file domain and a signed, short-lived query, here a made-up one.
fn asset(id: u32, name: &str) -> String {
    format!(
        "https://{ASSETS_HOST}{ASSETS_PATH}{id}?sp=r&sv=2018-11-09&sr=b&spr=https&se=2026-11-27T10%3A00%3A00Z&rscd=attachment%3B+filename%3D{name}&rsct=application%2Foctet-stream&sig=placeholdersignature%3D"
    )
}

fn is_asset(host: &str, path: &str, id: u32) -> bool {
    host == ASSETS_HOST
        && path
            .strip_prefix(ASSETS_PATH)
            .and_then(|rest| rest.split_once('?'))
            .is_some_and(|(at, _)| at == id.to_string())
}

fn installer(story: UpdateStory, clock: &Arc<dyn Clock>) -> FakeAnswer {
    match story {
        UpdateStory::HashMismatch => file(TAMPERED.to_vec()),
        UpdateStory::Ready => {
            let mut parts = Vec::new();
            for (at, part) in INSTALLER.chunks(PART).enumerate() {
                if at > 0 {
                    let clock = Arc::clone(clock);
                    parts.push(Part::pause(move || {
                        clock.sleep(PAUSE, &CancelToken::new());
                    }));
                }
                parts.push(Part::Bytes(part.to_vec()));
            }
            in_parts(Some(INSTALLER.len() as u64), parts)
        }
        _ => file(INSTALLER.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ed25519_dalek::{Signature, VerifyingKey};
    use ol_formats::latest_yml::{self, Yaml};
    use ol_platform_api::update_http::{
        BodyEnd, InstallerName, ReleaseTag, UpdateHttp, UpdateRequest,
    };
    use ol_platform_fake::FakeClock;
    use ol_testkit::testdata;
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;

    const WAIT: Duration = Duration::from_secs(30);
    const LIMIT: u64 = 64 * 1024;
    const RUNNING: &str = "1.0.0-beta.4";

    struct Asked {
        status: u16,
        body: Vec<u8>,
        hops: Vec<String>,
    }

    fn clock() -> Arc<FakeClock> {
        Arc::new(FakeClock::starting_at(datetime!(2026-11-06 16:46:23 UTC)))
    }

    fn tag() -> ReleaseTag {
        ReleaseTag::new(TAG).unwrap()
    }

    fn requests() -> [UpdateRequest; 3] {
        [
            UpdateRequest::latest_release(LIMIT, WAIT),
            UpdateRequest::manifest(&tag(), LIMIT, WAIT),
            UpdateRequest::installer(
                &tag(),
                &InstallerName::new(INSTALLER_NAME).unwrap(),
                50,
                WAIT,
            ),
        ]
    }

    // Follows every redirect the feed sends, each one where the updater's own rule lets it go.
    fn ask(http: &ScriptedUpdates, first: UpdateRequest) -> Result<Asked, HttpError> {
        let mut request = first;
        let mut hops = Vec::new();
        loop {
            let (status, location, body) = if request.ask() == UpdateAsk::Installer {
                let mut into = Vec::new();
                let answer = http
                    .download(&request, &mut into, &mut |_| {}, &CancelToken::new())
                    .map_err(|error| match error {
                        ol_platform_api::update_http::DownloadError::Network(error) => error,
                        other => panic!("{other:?}"),
                    })?;
                if (200..=299).contains(&answer.status) {
                    assert_eq!(answer.body, BodyEnd::Complete(into.len() as u64));
                }
                (answer.status, answer.location, into)
            } else {
                let answer = http.send(&request)?;
                (answer.status, answer.location, answer.body.unwrap())
            };
            if !(300..=399).contains(&status) {
                return Ok(Asked { status, body, hops });
            }
            let location = location.expect("a redirect names where it leads");
            request = request
                .redirected(&location)
                .unwrap_or_else(|| panic!("the updater would not follow {location}"));
            hops.push(request.url().to_string());
        }
    }

    fn story_feed(story: UpdateStory) -> (ScriptedUpdates, Arc<FakeFeed>, Arc<FakeClock>) {
        let clock = clock();
        let feed = Arc::new(FakeFeed::new().unwrap());
        (
            feed.scripted(story, RUNNING, Arc::clone(&clock) as Arc<dyn Clock>),
            feed,
            clock,
        )
    }

    fn text(asked: &Asked) -> String {
        String::from_utf8(asked.body.clone()).unwrap()
    }

    fn fixture(name: &str) -> String {
        fs::read_to_string(testdata(&format!("fixtures/updates/{name}"))).unwrap()
    }

    // Each value but the release date becomes `_`, its quotes kept.
    fn blanked(text: &str) -> String {
        text.split_inclusive('\n')
            .map(|line| match line.split_once(": ") {
                Some((key, value)) if key.trim_start_matches([' ', '-']) != "releaseDate" => {
                    let end = if value.ends_with('\n') { "\n" } else { "" };
                    let quote = if value.starts_with('\'') { "'" } else { "" };
                    format!("{key}: {quote}_{quote}{end}")
                }
                _ => line.to_owned(),
            })
            .collect()
    }

    fn field<'a>(manifest: &'a Yaml, key: &str) -> &'a str {
        match manifest.get(key) {
            Some(Yaml::Text(text)) => text,
            other => panic!("{key}: {other:?}"),
        }
    }

    #[test]
    fn every_story_has_a_name_it_is_found_by() {
        let names: Vec<&str> = UpdateStory::ALL.iter().map(|story| story.name()).collect();
        assert_eq!(
            names,
            [
                "ready",
                "up-to-date",
                "unsigned",
                "bad-signature",
                "hash-mismatch",
                "no-manifest",
                "http-503",
                "offline"
            ]
        );
        for story in UpdateStory::ALL {
            assert_eq!(UpdateStory::named(story.name()), Some(story));
        }
        for unknown in ["", "Ready", "ready ", "latest", "offline!"] {
            assert_eq!(UpdateStory::named(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn a_key_id_is_derived_as_the_fixtures_key_id_was() {
        let keys: Value = serde_json::from_str(&fixture("README-keys.json")).unwrap();
        let spki = STANDARD
            .decode(keys["throwawayPublicKeySpkiBase64"].as_str().unwrap())
            .unwrap();
        assert_eq!(spki.len(), 44);
        assert_eq!(spki[..12], ED25519_SPKI_PREFIX);
        assert_eq!(Some(key_id_of(&spki).as_str()), keys["keyId"].as_str());
    }

    #[test]
    fn the_manifests_have_the_shape_of_the_fixtures() {
        let feed = FakeFeed::new().unwrap();
        let signed = fixture("latest.yml");
        let unsigned = fixture("latest-unsigned.yml");
        assert!(signed.ends_with("'\n") && !signed.contains('\r'));
        assert_eq!(blanked(&feed.signed), blanked(&signed));
        assert_eq!(blanked(&feed.unsigned), blanked(&unsigned));
        assert_ne!(blanked(&signed), signed);
        assert!(feed.signed.starts_with(&feed.unsigned));
        let added: Vec<&str> = feed.signed[feed.unsigned.len()..].lines().collect();
        assert_eq!(added.len(), 2);
        assert!(
            feed.unsigned
                .contains(&format!("releaseDate: '{RELEASE_DATE}'\n"))
        );
    }

    #[test]
    fn the_made_manifest_reads_and_is_signed_by_the_feeds_key() {
        let feed = FakeFeed::new().unwrap();
        let manifest = latest_yml::read(feed.signed.as_bytes()).unwrap();
        assert_eq!(field(&manifest, "version"), VERSION);
        assert_eq!(field(&manifest, "path"), INSTALLER_NAME);
        let fixture = latest_yml::read(fixture("latest.yml").as_bytes()).unwrap();
        assert_eq!(field(&manifest, "sha512"), field(&fixture, "sha512"));
        let Some(Yaml::List(files)) = manifest.get("files") else {
            panic!("{manifest:?}");
        };
        assert_eq!(files.len(), 1);
        assert_eq!(field(&files[0], "url"), INSTALLER_NAME);
        assert_eq!(field(&files[0], "sha512"), field(&fixture, "sha512"));
        assert_eq!(files[0].get("size"), Some(&Yaml::Number("50".to_owned())));

        let (id, spki) = feed.release_key();
        assert_eq!(field(&manifest, "keyId"), id);
        let der = STANDARD.decode(&spki).unwrap();
        assert_eq!(der.len(), 44);
        assert_eq!(key_id_of(&der), id);
        let public = VerifyingKey::from_bytes(der[12..].try_into().unwrap()).unwrap();
        let signature: [u8; 64] = STANDARD
            .decode(field(&manifest, "signature"))
            .unwrap()
            .try_into()
            .unwrap();
        let payload = format!(
            "one-launch-update-v1\n{VERSION}\n{INSTALLER_NAME}\n{}\n50\n",
            field(&fixture, "sha512")
        );
        public
            .verify_strict(payload.as_bytes(), &Signature::from_bytes(&signature))
            .unwrap();
    }

    #[test]
    fn two_feeds_have_two_keys() {
        let (one, other) = (FakeFeed::new().unwrap(), FakeFeed::new().unwrap());
        assert_ne!(one.release_key(), other.release_key());
        assert_ne!(one.signed, other.signed);
        assert_eq!(one.unsigned, other.unsigned);
    }

    #[test]
    fn ready_answers_as_github_does_with_a_redirect_for_each_request() {
        let (http, feed, _) = story_feed(UpdateStory::Ready);
        let [latest, manifest, installer] = requests();

        let release = ask(&http, latest).unwrap();
        assert_eq!(release.status, 200);
        assert_eq!(
            release.hops,
            ["https://github.com/rjf2016/one-launch/releases/tag/v9.9.9"]
        );
        let json: Value = serde_json::from_slice(&release.body).unwrap();
        assert_eq!(json["tag_name"], TAG);

        let manifest = ask(&http, manifest).unwrap();
        assert_eq!(
            (manifest.status, text(&manifest)),
            (200, feed.signed.clone())
        );
        assert_eq!(manifest.hops.len(), 1);
        assert!(
            manifest.hops[0].starts_with("https://release-assets.githubusercontent.com/")
                && manifest.hops[0].contains('?'),
            "{}",
            manifest.hops[0]
        );

        let installer = ask(&http, installer).unwrap();
        assert_eq!(
            (installer.status, installer.body.as_slice()),
            (200, INSTALLER)
        );
        assert_eq!(installer.hops.len(), 1);
        assert!(installer.hops[0].starts_with("https://release-assets.githubusercontent.com/"));
        assert!(installer.hops[0].contains(INSTALLER_NAME));
        assert_ne!(installer.hops[0], manifest.hops[0]);

        let urls = http.urls();
        assert_eq!(urls.len(), 6);
        for url in urls {
            assert!(
                url.starts_with("https://github.com/rjf2016/one-launch/releases/")
                    || url.starts_with("https://release-assets.githubusercontent.com/"),
                "{url}"
            );
        }
    }

    #[test]
    fn readys_installer_comes_in_parts_with_a_pause_on_the_clock_between_them() {
        let (http, _, clock) = story_feed(UpdateStory::Ready);
        let before = clock.now();
        let [_, _, installer] = requests();
        let mut steps = Vec::new();
        let mut into = Vec::new();
        let moved = http
            .download(&installer, &mut into, &mut |_| {}, &CancelToken::new())
            .unwrap();
        let there = installer.redirected(&moved.location.unwrap()).unwrap();
        let mut into = Vec::new();
        let answer = http
            .download(
                &there,
                &mut into,
                &mut |bytes| steps.push((bytes, clock.now())),
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(answer.body, BodyEnd::Complete(50));
        assert_eq!(answer.declared, Some(50));
        assert_eq!(into, INSTALLER);
        let bytes: Vec<u64> = steps.iter().map(|(bytes, _)| *bytes).collect();
        assert_eq!(bytes, [10, 20, 30, 40, 50]);
        for (at, (_, when)) in steps.iter().enumerate() {
            assert_eq!(
                *when - before,
                PAUSE * u32::try_from(at).unwrap(),
                "part {at}"
            );
        }
    }

    #[test]
    fn up_to_date_serves_the_running_version_unsigned() {
        let (http, feed, _) = story_feed(UpdateStory::UpToDate);
        let [_, manifest, _] = requests();
        let manifest = text(&ask(&http, manifest).unwrap());
        assert!(
            manifest.starts_with(&format!("version: {RUNNING}\n")),
            "{manifest}"
        );
        assert!(!manifest.contains("signature"));
        assert_eq!(manifest.replacen(RUNNING, VERSION, 1), feed.unsigned);
    }

    #[test]
    fn unsigned_serves_the_release_without_its_signature() {
        let (http, feed, _) = story_feed(UpdateStory::Unsigned);
        let [_, manifest, installer] = requests();
        let manifest = text(&ask(&http, manifest).unwrap());
        assert_eq!(manifest, feed.unsigned);
        assert!(!manifest.contains("signature") && !manifest.contains("keyId"));
        assert_eq!(ask(&http, installer).unwrap().body, INSTALLER);
    }

    #[test]
    fn bad_signature_serves_the_signed_release_with_a_greater_version() {
        let (http, feed, _) = story_feed(UpdateStory::BadSignature);
        let [_, manifest, _] = requests();
        let manifest = text(&ask(&http, manifest).unwrap());
        assert!(manifest.starts_with("version: 9.9.10\n"), "{manifest}");
        assert_eq!(manifest.replacen(GREATER, VERSION, 1), feed.signed);
    }

    #[test]
    fn hash_mismatch_serves_the_signed_release_and_other_bytes_of_the_same_size() {
        let (http, feed, _) = story_feed(UpdateStory::HashMismatch);
        let [_, manifest, installer] = requests();
        assert_eq!(text(&ask(&http, manifest).unwrap()), feed.signed);
        let bytes = ask(&http, installer).unwrap().body;
        assert_eq!(bytes, TAMPERED);
        assert_eq!(bytes.len(), INSTALLER.len());
        assert_ne!(bytes, INSTALLER);
    }

    #[test]
    fn no_manifest_has_a_release_and_no_latest_yml() {
        let (http, _, _) = story_feed(UpdateStory::NoManifest);
        let [latest, manifest, _] = requests();
        assert_eq!(ask(&http, latest).unwrap().status, 200);
        let manifest = ask(&http, manifest).unwrap();
        assert_eq!((manifest.status, manifest.hops.len()), (404, 0));
    }

    #[test]
    fn http_503_answers_every_request_so() {
        let (http, _, _) = story_feed(UpdateStory::Http503);
        for request in requests() {
            let asked = ask(&http, request).unwrap();
            assert_eq!((asked.status, asked.hops.len()), (503, 0));
        }
    }

    #[test]
    fn offline_reaches_nothing() {
        let (http, _, _) = story_feed(UpdateStory::Offline);
        for request in requests() {
            assert!(matches!(ask(&http, request), Err(HttpError::Failed(_))));
        }
    }
}
