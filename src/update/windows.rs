use std::{path::Path, process::Command};

use anyhow::{Context, Result};

use super::{Release, download};

const SETUP: &str = "Logseq-Todo-Setup.exe";

#[derive(Debug)]
pub(crate) struct Installed(tempfile::TempDir);

impl Installed {
    pub(crate) fn restart(&mut self, _graph: Option<&Path>) -> Result<()> {
        Command::new(self.0.path().join(SETUP))
            .spawn()
            .context("Could not launch the update installer")?;
        // Inno Setup must be able to read the installer after the app exits.
        self.0.disable_cleanup(true);
        Ok(())
    }
}

pub(crate) fn install(release: &Release) -> Result<Installed> {
    let (url, hash) = release
        .installer_for(std::env::consts::ARCH)
        .context("No verifiable update installer")?;
    let staging = tempfile::Builder::new()
        .prefix("logseq-todo-update-")
        .tempdir()?;
    download(&url, &hash, &staging.path().join(SETUP))?;
    Ok(Installed(staging))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_installer_launch_does_not_keep_staging_after_exit() {
        let mut update = Installed(tempfile::tempdir().unwrap());
        let staging = update.0.path().to_owned();
        assert!(update.restart(None).is_err());
        assert!(staging.is_dir());
        drop(update);
        assert!(!staging.exists());
    }
}
