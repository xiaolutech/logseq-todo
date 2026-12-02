use std::{fs, path::Path, time::Duration};

use anyhow::{Context, Result};
use semver::Version;
use serde::Deserialize;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Installed, install};

const REPO: &str = "https://github.com/xiaolutech/logseq-todo";
const LATEST: &str = "https://api.github.com/repos/xiaolutech/logseq-todo/releases/latest";

#[derive(Debug)]
pub(crate) struct Release {
    tag: String,
    pub(crate) version: Version,
    #[cfg(any(test, target_os = "macos"))]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[cfg(any(test, target_os = "macos"))]
    assets: Vec<Asset>,
}

#[cfg(any(test, target_os = "macos"))]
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
        #[cfg(not(target_os = "macos"))]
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
        let name = format!("Logseq-Todo-{}-macos-{arch}.zip", self.tag);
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
    newer_release(&body, &Version::parse(env!("CARGO_PKG_VERSION"))?)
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
            #[cfg(any(test, target_os = "macos"))]
            assets: metadata.assets,
        }),
    )
}

pub(crate) fn automatic() -> bool {
    logseq_todo::paths::automatic_updates().is_none_or(|path| automatic_at(&path))
}

fn automatic_at(path: &Path) -> bool {
    fs::read_to_string(path).ok().as_deref() != Some("off")
}

pub(crate) fn save_automatic(enabled: bool) -> Result<()> {
    let path = logseq_todo::paths::automatic_updates().context("No configuration directory")?;
    save_automatic_at(&path, enabled)
}

fn save_automatic_at(path: &Path, enabled: bool) -> Result<()> {
    fs::create_dir_all(path.parent().context("No configuration directory")?)?;
    fs::write(path, if enabled { "on" } else { "off" })?;
    Ok(())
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
    fn only_newer_stable_published_versions_are_offered() {
        let current = Version::new(0, 1, 2);
        for (tag, draft, prerelease) in [
            ("v0.1.1", false, false),
            ("v0.1.2", false, false),
            ("v0.1.2+build.2", false, false),
            ("v0.1.3", true, false),
            ("v0.1.3", false, true),
            ("v0.1.3-rc.1", false, false),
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

    #[test]
    fn automatic_checks_default_on_and_can_be_disabled_and_reenabled() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config/automatic-updates");
        assert!(automatic_at(&path));
        save_automatic_at(&path, false).unwrap();
        assert!(!automatic_at(&path));
        save_automatic_at(&path, true).unwrap();
        assert!(automatic_at(&path));
    }
}
