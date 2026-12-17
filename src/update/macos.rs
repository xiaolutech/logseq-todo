use std::{
    ffi::CString,
    fs, io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use anyhow::{Context, Result, ensure};
use semver::Version;

use super::{Release, download};
use logseq_todo::paths;

const APP: &str = "Logseq Todo.app";
const BINARY: &str = "Contents/MacOS/logseq-todo";

#[derive(Debug)]
pub(crate) struct Installed(PathBuf);

impl Installed {
    pub(crate) fn restart(&self, graph: Option<&Path>) -> Result<()> {
        let mut command = Command::new("/usr/bin/open");
        command.args(["-n", "-a"]).arg(&self.0);
        if let Some(graph) = graph {
            command.arg("--args").arg(graph);
        }
        run(&mut command)?;
        Ok(())
    }
}

#[cfg(test)]
impl Installed {
    /// A stand-in for a UI test that replaces the launch itself; it is never started.
    pub(crate) fn for_test() -> Self {
        Self(PathBuf::new())
    }
}

fn installed_bundle() -> Result<PathBuf> {
    ensure!(
        cfg!(target_arch = "aarch64"),
        "No macOS update for this architecture"
    );
    let executable = std::env::current_exe()?.canonicalize()?;
    let app = executable
        .ancestors()
        .nth(3)
        .context("Not running in an app bundle")?;
    ensure!(
        app.extension().is_some_and(|extension| extension == "app")
            && executable == app.join(BINARY),
        "Not running in an app bundle"
    );
    Ok(app.to_owned())
}

/// Whether `install` could run at all: a bundle to replace, a writable directory beside it, and a
/// Developer ID team to demand of the download. An ad-hoc build — a local `script/install-mac`, or
/// a fork's artifact — has no team, so offering it "Download and install" would promise a button
/// that always fails.
pub(super) fn can_stage_update() -> bool {
    installed_bundle().and_then(|app| installable(&app)).is_ok()
}

/// Keep in step with the checks `install` makes before it touches the network.
fn installable(app: &Path) -> Result<()> {
    staging_dir(app)?;
    signing_requirement(app)?;
    Ok(())
}

fn staging_dir(app: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::tempdir_in(
        app.parent().context("No installation directory")?,
    )?)
}

pub(crate) fn install(release: &Release) -> Result<Installed> {
    let (url, hash) = release.archive().context("No verifiable update archive")?;
    let app = installed_bundle()?;
    let signed_by = signing_requirement(&app)?;
    verify_signature(&app, &signed_by)?;
    let staging = staging_dir(&app)?;
    let zip = staging.path().join("update.zip");
    download(&url, &hash, &zip)?;

    let extracted = staging.path().join("unpacked");
    fs::create_dir(&extracted)?;
    run(Command::new("/usr/bin/tar")
        .args(["--mac-metadata", "-xf"])
        .arg(zip)
        .arg("-C")
        .arg(&extracted))?;
    let candidate = extracted.join(APP);
    ensure!(
        candidate.symlink_metadata()?.is_dir(),
        "Update is not an app bundle"
    );
    ensure!(
        candidate.join(BINARY).symlink_metadata()?.is_file(),
        "Update has no executable"
    );
    verify_signature(&candidate, &signed_by)?;
    run(Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(&candidate))?;
    let version = bundle_version(&candidate)?;
    ensure!(
        version == release.version && version.cmp_precedence(&bundle_version(&app)?).is_gt(),
        "Update bundle version does not match the newer release"
    );
    swap_bundles(&app, &candidate)?;
    Ok(Installed(app))
}

fn bundle_version(app: &Path) -> Result<Version> {
    let output = run(Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleShortVersionString"])
        .arg(app.join("Contents/Info.plist")))?;
    Ok(Version::parse(std::str::from_utf8(&output.stdout)?.trim())?)
}

fn signing_requirement(app: &Path) -> Result<String> {
    let output = run(Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=4"])
        .arg(app))?;
    let output = std::str::from_utf8(&output.stderr)?;
    let team = output
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .filter(|team| {
            team.len() == 10
                && team
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        })
        .context("Installed app has no Developer ID team")?;
    Ok(format!(
        "=identifier \"{}\" and anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"{team}\"",
        paths::identifier()
    ))
}

fn verify_signature(app: &Path, requirement: &str) -> Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R", requirement])
        .arg(app))?;
    Ok(())
}

fn swap_bundles(app: &Path, candidate: &Path) -> Result<()> {
    let app = CString::new(app.as_os_str().as_bytes())?;
    let candidate = CString::new(candidate.as_os_str().as_bytes())?;
    // RENAME_SWAP leaves the installed bundle untouched if the exchange fails.
    let result = unsafe { libc::renamex_np(app.as_ptr(), candidate.as_ptr(), libc::RENAME_SWAP) };
    if result != 0 {
        return Err(io::Error::last_os_error()).context("Could not replace installed app");
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<Output> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{}: {}",
        command.get_program().display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_requires_a_directory_next_to_the_bundle() {
        let tmp = tempfile::tempdir().unwrap();
        let staging = staging_dir(&tmp.path().join(APP)).unwrap();
        assert_eq!(staging.path().parent(), Some(tmp.path()));
        let not_a_directory = tmp.path().join("file");
        fs::write(&not_a_directory, b"").unwrap();
        assert!(staging_dir(&not_a_directory.join(APP)).is_err());
    }

    /// `script/bundle-mac` signs ad-hoc without a Developer ID identity, and `install` cannot
    /// trust a download from a bundle it could not identify. The update check must therefore not
    /// offer to install over one.
    #[test]
    fn an_ad_hoc_bundle_is_not_installable() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join(APP);
        let executable = app.join(BINARY);
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::write(&executable, b"").unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            include_str!("../../packaging/Info.plist"),
        )
        .unwrap();
        run(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app))
        .unwrap();

        let error = installable(&app).unwrap_err();
        assert!(
            error.to_string().contains("no Developer ID team"),
            "{error:#}"
        );
    }

    #[test]
    fn exchanges_bundles_without_removing_the_installed_path() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Installed.app");
        let next = tmp.path().join("Candidate.app");
        fs::create_dir(&app).unwrap();
        fs::create_dir(&next).unwrap();
        fs::write(app.join("old"), b"").unwrap();
        fs::write(next.join("new"), b"").unwrap();
        swap_bundles(&app, &next).unwrap();
        assert!(app.join("new").is_file());
        assert!(next.join("old").is_file());
        assert!(swap_bundles(&app, &tmp.path().join("missing")).is_err());
        assert!(app.join("new").is_file());
    }
}
