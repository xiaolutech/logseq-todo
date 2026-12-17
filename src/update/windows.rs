use std::{
    ffi::OsString,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use super::{Release, download};

const SETUP: &str = "Logseq-Todo-Setup.exe";
const STAGING_PREFIX: &str = "installer-";
const LAUNCHED: &str = "launched";
const RETENTION: Duration = Duration::from_secs(24 * 60 * 60);
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{0F356277-05E7-41F1-9960-283ECCA83E23}_is1";
const EXE: &str = "logseq-todo.exe";

#[derive(Debug)]
struct Installation {
    directory: PathBuf,
    scope: &'static str,
}

fn matches_installation(exe: &Path, directory: &Path) -> bool {
    dunce::canonicalize(directory.join(EXE)).is_ok_and(|installed| installed == exe)
}

fn installation() -> Option<Installation> {
    let exe = dunce::canonicalize(std::env::current_exe().ok()?).ok()?;
    [(CURRENT_USER, "/CURRENTUSER"), (LOCAL_MACHINE, "/ALLUSERS")]
        .into_iter()
        .find_map(|(hive, scope)| {
            let key = hive.open(UNINSTALL_KEY).ok()?;
            let directory =
                PathBuf::from(key.get_hstring("Inno Setup: App Path").ok()?.to_os_string());
            (directory.is_absolute() && matches_installation(&exe, &directory))
                .then_some(Installation { directory, scope })
        })
}

pub(super) fn can_stage_update() -> bool {
    installation().is_some()
}

#[derive(Debug)]
pub(crate) struct Installed {
    staging: tempfile::TempDir,
    installation: Installation,
}

fn graph_argument(graph: &Path) -> OsString {
    // Inno's parameter parser removes quotes without treating backslashes as escapes.
    let mut argument = OsString::from("\"/LogseqTodoGraph=");
    argument.push(graph);
    argument.push("\"");
    argument
}

impl Installed {
    pub(crate) fn restart(&mut self, graph: Option<&Path>) -> Result<()> {
        let mut directory = OsString::from("/DIR=");
        directory.push(&self.installation.directory);
        let mut command = Command::new(self.staging.path().join(SETUP));
        command.arg(self.installation.scope).arg(directory);
        if let Some(graph) = graph {
            command.raw_arg(graph_argument(graph));
        }
        command
            .spawn()
            .context("Could not launch the update installer")?;
        // Inno Setup must be able to read the installer after the app exits.
        self.staging.disable_cleanup(true);
        let _ = fs::File::create(self.staging.path().join(LAUNCHED));
        Ok(())
    }
}

#[cfg(test)]
impl Installed {
    /// A stand-in for a UI test that replaces the launch itself; it is never started.
    pub(crate) fn for_test() -> Self {
        Self {
            staging: tempfile::tempdir().unwrap(),
            installation: Installation {
                directory: PathBuf::new(),
                scope: "/CURRENTUSER",
            },
        }
    }
}

fn clean_stale_installers(root: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGING_PREFIX)
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let path = entry.path();
        let age = path
            .join(LAUNCHED)
            .metadata()
            .and_then(|marker| marker.modified())
            .ok()
            .and_then(|launched| now.duration_since(launched).ok());
        if age.is_some_and(|age| age >= RETENTION) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

pub(crate) fn install(release: &Release) -> Result<Installed> {
    let installation = installation().context("Not running an Inno Setup installation")?;
    let (url, hash) = release
        .installer_for(std::env::consts::ARCH)
        .context("No verifiable update installer")?;
    let root = std::env::temp_dir().join("XiaoLuTech-LogseqTodo-Updates");
    fs::create_dir_all(&root)?;
    clean_stale_installers(&root, SystemTime::now());
    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(root)?;
    download(&url, &hash, &staging.path().join(SETUP))?;
    Ok(Installed {
        staging,
        installation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_removes_only_stale_launched_installers() {
        let tmp = tempfile::tempdir().unwrap();
        let launched = tmp.path().join("installer-launched");
        let staged = tmp.path().join("installer-staged");
        let unrelated = tmp.path().join("unrelated");
        for directory in [&launched, &staged, &unrelated] {
            fs::create_dir(directory).unwrap();
            fs::write(directory.join(SETUP), b"").unwrap();
        }
        let marker = launched.join(LAUNCHED);
        fs::write(&marker, b"").unwrap();
        fs::write(unrelated.join(LAUNCHED), b"").unwrap();
        let launch_time = marker.metadata().unwrap().modified().unwrap();
        clean_stale_installers(tmp.path(), launch_time);
        assert!(launched.is_dir());

        clean_stale_installers(tmp.path(), launch_time + RETENTION);
        assert!(!launched.exists());
        assert!(staged.is_dir());
        assert!(unrelated.is_dir());
    }

    #[test]
    fn graph_argument_keeps_spaces_and_a_root_backslash_for_inno() {
        assert_eq!(
            graph_argument(Path::new(r"C:\My Notes\Graph B")),
            r#""/LogseqTodoGraph=C:\My Notes\Graph B""#
        );
        assert_eq!(
            graph_argument(Path::new(r"C:\")),
            r#""/LogseqTodoGraph=C:\""#
        );
    }

    #[test]
    fn only_the_registered_copy_of_the_exe_is_installable() {
        let tmp = tempfile::tempdir().unwrap();
        let installed = tmp.path().join("Custom Install");
        let wheel = tmp.path().join("Python Scripts");
        for directory in [&installed, &wheel] {
            std::fs::create_dir(directory).unwrap();
            std::fs::write(directory.join(EXE), b"").unwrap();
        }
        let installed_exe = dunce::canonicalize(installed.join(EXE)).unwrap();
        let wheel_exe = dunce::canonicalize(wheel.join(EXE)).unwrap();
        assert!(matches_installation(&installed_exe, &installed));
        assert!(!matches_installation(&wheel_exe, &installed));
    }

    #[test]
    fn failed_installer_launch_does_not_keep_staging_after_exit() {
        let mut update = Installed {
            staging: tempfile::tempdir().unwrap(),
            installation: Installation {
                directory: PathBuf::from(r"C:\Logseq Todo"),
                scope: "/CURRENTUSER",
            },
        };
        let staging = update.staging.path().to_owned();
        assert!(update.restart(None).is_err());
        assert!(staging.is_dir());
        drop(update);
        assert!(!staging.exists());
    }
}
