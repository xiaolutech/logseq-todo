use std::{
    ffi::OsString,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use super::{Release, download};

const SETUP: &str = "Logseq-Todo-Setup.exe";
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
        Ok(())
    }
}

pub(crate) fn install(release: &Release) -> Result<Installed> {
    let installation = installation().context("Not running an Inno Setup installation")?;
    let (url, hash) = release
        .installer_for(std::env::consts::ARCH)
        .context("No verifiable update installer")?;
    let staging = tempfile::Builder::new()
        .prefix("logseq-todo-update-")
        .tempdir()?;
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
