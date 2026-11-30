use anyhow::Result;
use time::OffsetDateTime;
use time::macros::format_description;

pub fn release_date(at: OffsetDateTime) -> Result<String> {
    let format =
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
    Ok(at.to_offset(time::UtcOffset::UTC).format(&format)?)
}

pub fn latest_yml(version: &str, file: &str, sha512: &str, size: u64, date: &str) -> String {
    format!(
        "version: {version}\nfiles:\n  - url: {file}\n    sha512: {sha512}\n    size: {size}\npath: {file}\nsha512: {sha512}\nreleaseDate: '{date}'\n"
    )
}

pub fn built_line(name: &str, size: u64, sha512: &str) -> String {
    format!(
        "Built installer: {name}, {size} bytes, SHA-512 {sha512} (give this SHA-512 to sign-manifest as --built-sha512)"
    )
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::workspace;

    #[test]
    fn latest_yml_has_the_fixtures_shape_to_the_byte() {
        let fixture = workspace::read("testdata/fixtures/updates/latest-unsigned.yml").unwrap();
        let field = |name: &str| {
            fixture
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .unwrap()
                .to_owned()
        };
        let sha512 = field("sha512: ");
        let date = field("releaseDate: ").trim_matches('\'').to_owned();
        assert_eq!(
            latest_yml(
                "1.0.0-beta.4",
                "OneLaunch-1.0.0-beta.4-setup.exe",
                &sha512,
                50,
                &date
            ),
            fixture
        );
        assert!(!fixture.contains('\r'));
    }

    #[test]
    fn the_release_date_is_utc_with_milliseconds() {
        assert_eq!(
            release_date(datetime!(2026-11-20 0:00 UTC)).unwrap(),
            "2026-11-20T00:00:00.000Z"
        );
        assert_eq!(
            release_date(datetime!(2026-11-20 13:04:05.678_9 +02:00)).unwrap(),
            "2026-11-20T11:04:05.678Z"
        );
    }
}
