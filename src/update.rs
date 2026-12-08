#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::{fs::File, io, path::Path};
use std::{sync::LazyLock, time::Duration};

use anyhow::Result;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use anyhow::ensure;
use semver::Version;
use serde::Deserialize;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use sha2::{Digest, Sha256};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Installed, install};
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(crate) use windows::{Installed, install};

const REPO: &str = "https://github.com/xiaolutech/logseq-todo";
const RELEASES: &str = "https://api.github.com/repos/xiaolutech/logseq-todo/releases";
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const CHINESE_NOTES: &str = "<!-- lang:zh -->";

#[derive(Debug)]
pub(crate) struct Release {
    tag: String,
    pub(crate) version: Version,
    pub(crate) notes: Option<String>,
    #[cfg(any(test, target_os = "macos", target_os = "windows"))]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    #[cfg(any(test, target_os = "macos", target_os = "windows"))]
    assets: Vec<Asset>,
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

impl Release {
    pub(crate) fn page(&self) -> String {
        format!("{REPO}/releases/tag/{}", self.tag)
    }

    pub(crate) fn can_install(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.archive().is_some() && macos::can_stage_update()
        }
        #[cfg(target_os = "windows")]
        {
            self.installer_for(std::env::consts::ARCH).is_some() && windows::can_stage_update()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            false
        }
    }

    #[cfg(target_os = "macos")]
    fn archive(&self) -> Option<(String, [u8; 32])> {
        self.archive_for(std::env::consts::ARCH)
    }

    #[cfg(any(test, target_os = "macos"))]
    fn archive_for(&self, arch: &str) -> Option<(String, [u8; 32])> {
        self.asset(&format!("macos-{arch}.zip"))
    }

    #[cfg(any(test, target_os = "windows"))]
    fn installer_for(&self, arch: &str) -> Option<(String, [u8; 32])> {
        self.asset(&format!("windows-{arch}-setup.exe"))
    }

    #[cfg(any(test, target_os = "macos", target_os = "windows"))]
    fn asset(&self, suffix: &str) -> Option<(String, [u8; 32])> {
        let name = format!("Logseq-Todo-{}-{suffix}", self.tag);
        let asset = self.assets.iter().find(|asset| asset.name == name)?;
        let mut hash = [0; 32];
        hex::decode_to_slice(asset.digest.as_deref()?.strip_prefix("sha256:")?, &mut hash).ok()?;
        Some((
            format!("{REPO}/releases/download/{}/{name}", self.tag),
            hash,
        ))
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn download(url: &str, hash: &[u8; 32], destination: &Path) -> Result<()> {
    let mut response = agent(Duration::from_secs(180)).get(url).call()?;
    let mut body = response
        .body_mut()
        .with_config()
        .limit(200 * 1024 * 1024)
        .reader();
    io::copy(&mut body, &mut File::create(destination)?)?;
    verify_download(File::open(destination)?, hash)
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn verify_download(mut payload: impl std::io::Read, hash: &[u8; 32]) -> Result<()> {
    let mut hasher = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let read = payload.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    ensure!(&digest == hash, "Update asset checksum mismatch");
    Ok(())
}

pub(crate) fn check() -> Result<Option<Release>> {
    let Some(body) = fetch_release(&format!("{RELEASES}/latest"))? else {
        return Ok(None);
    };
    newer_release(&body, &Version::parse(VERSION)?)
}

fn fetch_release(url: &str) -> Result<Option<Vec<u8>>> {
    let response = agent(Duration::from_secs(15))
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            concat!("logseq-todo/", env!("CARGO_PKG_VERSION")),
        )
        .call();
    match response {
        Ok(mut response) => Ok(Some(
            response
                .body_mut()
                .with_config()
                .limit(1024 * 1024)
                .read_to_vec()?,
        )),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn newer_release(body: &[u8], current: &Version) -> Result<Option<Release>> {
    let metadata: Metadata = serde_json::from_slice(body)?;
    let Metadata {
        tag_name,
        draft,
        prerelease,
        ..
    } = metadata;
    let Some(version) = tag_name
        .strip_prefix('v')
        .and_then(|tag| Version::parse(tag).ok())
    else {
        return Ok(None);
    };
    Ok(
        (!draft
            && !prerelease
            && version.pre.is_empty()
            && version.cmp_precedence(current).is_gt())
        .then_some(Release {
            tag: tag_name,
            version,
            notes: nonempty_notes(metadata.body),
            #[cfg(any(test, target_os = "macos", target_os = "windows"))]
            assets: metadata.assets,
        }),
    )
}

pub(crate) fn fetch_installed_notes() -> Result<Option<String>> {
    let tag = format!("v{VERSION}");
    let Some(body) = fetch_release(&format!("{RELEASES}/tags/{tag}"))? else {
        return Ok(None);
    };
    published_notes(&body, &tag)
}

fn published_notes(body: &[u8], tag: &str) -> Result<Option<String>> {
    let release: Metadata = serde_json::from_slice(body)?;
    if release.draft || release.prerelease || release.tag_name != tag {
        return Ok(None);
    }
    Ok(nonempty_notes(release.body))
}

fn nonempty_notes(body: Option<String>) -> Option<String> {
    body.map(|body| body.trim().to_owned())
        .filter(|body| !body.is_empty())
}

pub(crate) fn localized_notes<'a>(body: &'a str, language: &str) -> &'a str {
    let Some((english, chinese)) = body.split_once(CHINESE_NOTES) else {
        return body;
    };
    let chinese = chinese.trim();
    if language == "zh-CN" && !chinese.is_empty() {
        chinese
    } else {
        english.trim()
    }
}

pub(crate) fn installed_notes(last_seen: Option<&str>) -> Option<String> {
    if last_seen == Some(VERSION) {
        return None;
    }
    let current = changelog_section(CHANGELOG, VERSION);
    // Cutting a release has to move its notes from `[Unreleased]` to their own heading, and that
    // step is easy to miss: without it the shipped release carries no notes at all, so nothing
    // records that the user has seen them and the news never arrives.
    debug_assert!(
        current.is_some(),
        "CHANGELOG.md has no notes under `## [{VERSION}]`: move the release's notes there"
    );
    current
}

/// One released version's notes, as `CHANGELOG.md` records them.
pub(crate) struct ChangelogRelease {
    pub(crate) version: Version,
    pub(crate) date: Option<chrono::NaiveDate>,
    /// The section as written, both languages included; `localized_notes` picks one.
    pub(crate) notes: String,
}

/// Every version in `CHANGELOG.md`, newest first, for the release notes page.
pub(crate) fn changelog() -> &'static [ChangelogRelease] {
    static RELEASES: LazyLock<Vec<ChangelogRelease>> = LazyLock::new(|| parse_changelog(CHANGELOG));
    &RELEASES
}

fn parse_changelog(changelog: &str) -> Vec<ChangelogRelease> {
    let mut releases = Vec::new();
    let mut lines = changelog.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((version, rest)) = line
            .strip_prefix("## [")
            .and_then(|line| line.split_once(']'))
        else {
            continue;
        };
        let Ok(version) = Version::parse(version) else {
            continue;
        };
        let date = rest
            .trim()
            .strip_prefix("- ")
            .and_then(|date| date.parse().ok());
        let mut body = String::new();
        while let Some(line) = lines.next_if(|line| !line.starts_with("## [")) {
            body.push_str(line);
            body.push('\n');
        }
        if !body.trim().is_empty() {
            releases.push(ChangelogRelease {
                version,
                date,
                notes: body.trim().to_owned(),
            });
        }
    }
    releases.sort_by(|a, b| b.version.cmp(&a.version));
    releases
}

fn changelog_section(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("[{version}]");
    let notes = changelog
        .lines()
        .skip_while(|line| {
            let mut words = line.split_ascii_whitespace();
            words.next() != Some("##") || words.next() != Some(heading.as_str())
        })
        .skip(1)
        .take_while(|line| line.split_ascii_whitespace().next() != Some("##"))
        .collect::<Vec<_>>()
        .join("\n");
    let notes = notes.trim();
    (!notes.is_empty()).then(|| notes.to_owned())
}

#[cfg(test)]
impl Release {
    pub(crate) fn with_notes_for_test(notes: Option<&str>) -> Self {
        let version = Version::new(99, 0, 0);
        Self {
            tag: format!("v{version}"),
            version,
            notes: notes.map(str::to_owned),
            assets: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metadata(tag: &str, draft: bool, prerelease: bool) -> serde_json::Value {
        json!({
            "tag_name": tag,
            "draft": draft,
            "prerelease": prerelease,
            "assets": [{
                "name": format!("Logseq-Todo-{tag}-windows-x86_64-setup.exe"),
                "digest": format!("sha256:{}", "cd".repeat(32))
            }, {
                "name": format!("Logseq-Todo-{tag}-macos-aarch64.zip"),
                "digest": format!("sha256:{}", "ab".repeat(32))
            }]
        })
    }

    #[test]
    fn the_changelog_lists_released_versions_newest_first() {
        let releases = changelog();
        assert_eq!(releases[0].version.to_string(), VERSION);
        assert!(
            releases.len() > 1,
            "only the shipped version is in CHANGELOG.md"
        );
        assert!(
            releases
                .windows(2)
                .all(|pair| pair[0].version > pair[1].version),
            "the history is not ordered newest first"
        );
        assert!(
            releases.iter().all(|release| release.date.is_some()),
            "a released section has no date"
        );
        assert!(
            releases
                .iter()
                .all(|release| !release.notes.trim().is_empty()),
            "a released section has no notes"
        );
    }

    #[test]
    fn uses_notes_only_from_the_current_changelog_section() {
        let log = "## [Unreleased]\r\n\r\n- Soon\r\n## [1.2.30] - 2026-12-05\r\n\r\n- Other\r\n## [1.2.3] - 2026-12-01\r\n\r\n### Added\r\n\r\n- New\r\n\r\n## [1.2.2]\r\n- Old";
        assert_eq!(
            changelog_section(log, "1.2.3").as_deref(),
            Some("### Added\n\n- New")
        );
        assert_eq!(changelog_section(log, "1.2.4"), None);
        // A release whose notes were never moved out of `[Unreleased]` has none of its own.
        assert_eq!(
            changelog_section("## [Unreleased]\n\n- Soon\n", "1.2.3"),
            None
        );
        assert_eq!(
            changelog_section("## [1.2.3]\n\n## [1.2.2]\n- Old", "1.2.3"),
            None
        );
    }

    #[test]
    fn bilingual_notes_follow_the_app_language() {
        let notes =
            "### Features\n\n- Edit repeaters.\n\n<!-- lang:zh -->\n\n### 功能\n\n- 编辑重复规则。";
        assert_eq!(
            localized_notes(notes, "en"),
            "### Features\n\n- Edit repeaters."
        );
        assert_eq!(
            localized_notes(notes, "zh-CN"),
            "### 功能\n\n- 编辑重复规则。"
        );
        let english = "Single-language notes";
        assert_eq!(localized_notes(english, "en"), english);
        assert_eq!(localized_notes(english, "zh-CN"), english);
        assert_eq!(
            localized_notes("English\n<!-- lang:zh -->\n ", "zh-CN"),
            "English"
        );
        let embedded = changelog_section(CHANGELOG, "0.8.0").unwrap();
        assert!(!localized_notes(&embedded, "en").contains(CHINESE_NOTES));
        assert_ne!(
            localized_notes(&embedded, "en"),
            localized_notes(&embedded, "zh-CN")
        );
    }

    /// The release that ships this build must carry notes of its own, and they must read in both
    /// languages: they are the one thing that tells an upgraded user what changed.
    #[test]
    fn the_shipped_release_has_notes_in_both_languages() {
        let notes = changelog_section(CHANGELOG, VERSION)
            .expect("CHANGELOG.md has no notes under this build's version");
        assert!(notes.contains(CHINESE_NOTES), "{notes}");
        for language in ["en", "zh-CN"] {
            assert!(!localized_notes(&notes, language).is_empty(), "{language}");
        }
        assert_ne!(
            localized_notes(&notes, "en"),
            localized_notes(&notes, "zh-CN")
        );
    }

    #[test]
    fn installed_notes_only_read_the_matching_published_release() {
        let tag = "v0.1.3";
        for (metadata_tag, draft, prerelease, found) in [
            (tag, false, false, true),
            (tag, true, false, false),
            (tag, false, true, false),
            ("v0.1.4", false, false, false),
        ] {
            let mut data = metadata(metadata_tag, draft, prerelease);
            data["body"] = json!("Release notes");
            let notes = published_notes(data.to_string().as_bytes(), tag).unwrap();
            assert_eq!(notes.as_deref(), found.then_some("Release notes"));
        }
    }

    #[test]
    fn reads_github_notes_without_requiring_a_body() {
        let current = Version::new(0, 1, 2);
        let mut data = metadata("v0.1.3", false, false);
        for (body, expected) in [
            (None, None),
            (Some(serde_json::Value::Null), None),
            (Some(json!(" \n ")), None),
            (
                Some(json!("\n### Added\n\n- Search\n")),
                Some("### Added\n\n- Search"),
            ),
        ] {
            if let Some(body) = body {
                data["body"] = body;
            }
            let release = newer_release(data.to_string().as_bytes(), &current)
                .unwrap()
                .unwrap();
            assert_eq!(release.notes.as_deref(), expected);
        }
    }

    #[test]
    fn only_newer_stable_published_versions_are_offered() {
        let current = Version::new(0, 1, 2);
        for (tag, draft, prerelease) in [
            ("v0.1.1", false, false),
            ("v0.1.2", false, false),
            ("v0.1.2+build.2", false, false),
            ("v0.1.3", true, false),
            ("v0.1.3", false, true),
            ("v0.1.3-rc.1", false, false),
            ("nightly", false, false),
            ("../v0.1.3", false, false),
        ] {
            assert!(
                newer_release(
                    &metadata(tag, draft, prerelease).to_string().into_bytes(),
                    &current
                )
                .unwrap()
                .is_none(),
                "{tag}"
            );
        }
        let release = newer_release(
            &metadata("v0.1.10", false, false).to_string().into_bytes(),
            &current,
        )
        .unwrap()
        .unwrap();
        assert_eq!(release.version, Version::new(0, 1, 10));
        assert_eq!(release.page(), format!("{REPO}/releases/tag/v0.1.10"));
        assert_eq!(
            release.archive_for("aarch64"),
            Some((
                format!("{REPO}/releases/download/v0.1.10/Logseq-Todo-v0.1.10-macos-aarch64.zip"),
                [0xab; 32]
            ))
        );
        assert!(release.archive_for("x86_64").is_none());
    }

    #[test]
    fn windows_installer_matches_the_release_version_and_architecture() {
        let current = Version::new(0, 1, 2);
        let mut data = metadata("v0.1.3", false, false);
        let release = newer_release(data.to_string().as_bytes(), &current)
            .unwrap()
            .unwrap();
        assert_eq!(
            release.installer_for("x86_64"),
            Some((
                format!(
                    "{REPO}/releases/download/v0.1.3/Logseq-Todo-v0.1.3-windows-x86_64-setup.exe"
                ),
                [0xcd; 32]
            ))
        );
        assert!(release.installer_for("aarch64").is_none());
        data["assets"][0]["digest"] = json!(null);
        let release = newer_release(data.to_string().as_bytes(), &current)
            .unwrap()
            .unwrap();
        assert!(release.installer_for("x86_64").is_none());
    }

    #[test]
    fn download_verification_rejects_modified_payload() {
        let hash = Sha256::digest(b"installer").into();
        assert!(verify_download(&b"installer"[..], &hash).is_ok());
        assert!(verify_download(&b"modified"[..], &hash).is_err());
    }

    #[test]
    fn an_asset_without_the_expected_name_and_digest_is_not_installable() {
        let current = Version::new(0, 1, 2);
        let mut data = metadata("v0.1.3", false, false);
        for (name, digest) in [
            ("other.zip", json!(format!("sha256:{}", "ab".repeat(32)))),
            (
                "Logseq-Todo-v0.1.3.zip",
                json!(format!("sha256:{}", "ab".repeat(32))),
            ),
            (
                "Logseq-Todo-v0.1.3-macos-x86_64.zip",
                json!(format!("sha256:{}", "ab".repeat(32))),
            ),
            ("Logseq-Todo-v0.1.3-macos-aarch64.zip", json!(null)),
            ("Logseq-Todo-v0.1.3-macos-aarch64.zip", json!("sha256:xyz")),
        ] {
            data["assets"] = json!([{ "name": name, "digest": digest }]);
            let release = newer_release(data.to_string().as_bytes(), &current)
                .unwrap()
                .unwrap();
            assert!(release.archive_for("aarch64").is_none());
        }
    }
}
