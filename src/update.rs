use std::time::Duration;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::{fs::File, io, path::Path};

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
const LATEST: &str = "https://api.github.com/repos/xiaolutech/logseq-todo/releases/latest";
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");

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
    let response = agent(Duration::from_secs(15))
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            concat!("logseq-todo/", env!("CARGO_PKG_VERSION")),
        )
        .call();
    let body = match response {
        Ok(mut response) => response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_to_vec()?,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    newer_release(&body, &Version::parse(VERSION)?)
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
            notes: metadata
                .body
                .map(|body| body.trim().to_owned())
                .filter(|body| !body.is_empty()),
            #[cfg(any(test, target_os = "macos", target_os = "windows"))]
            assets: metadata.assets,
        }),
    )
}

pub(crate) fn installed_notes(last_seen: Option<&str>) -> Option<String> {
    if last_seen == Some(VERSION) {
        return None;
    }
    changelog_section(CHANGELOG, VERSION)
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
    fn uses_notes_only_from_the_current_changelog_section() {
        let log = "## [Unreleased]\r\n\r\n- Soon\r\n## [1.2.30] - 2026-12-05\r\n\r\n- Other\r\n## [1.2.3] - 2026-12-01\r\n\r\n### Added\r\n\r\n- New\r\n\r\n## [1.2.2]\r\n- Old";
        assert_eq!(
            changelog_section(log, "1.2.3").as_deref(),
            Some("### Added\n\n- New")
        );
        assert_eq!(changelog_section(log, "1.2.4"), None);
        assert_eq!(
            changelog_section("## [1.2.3]\n\n## [1.2.2]\n- Old", "1.2.3"),
            None
        );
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
