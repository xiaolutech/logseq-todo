use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use logseq_todo::paths;

#[derive(Default)]
pub(super) struct AppearancePreferences {
    pub(super) theme: Option<PathBuf>,
    pub(super) density: Option<PathBuf>,
}

impl AppearancePreferences {
    pub(super) fn for_user() -> Self {
        Self {
            theme: paths::theme(),
            density: paths::density(),
        }
    }

    pub(super) fn dark(&self) -> bool {
        load(self.theme.as_deref(), "dark")
    }

    pub(super) fn compact(&self) -> bool {
        load(self.density.as_deref(), "compact")
    }

    pub(super) fn save_theme(&self, dark: bool) -> Result<()> {
        save(self.theme.as_deref(), if dark { "dark" } else { "light" })
    }

    pub(super) fn save_density(&self, compact: bool) -> Result<()> {
        save(
            self.density.as_deref(),
            if compact { "compact" } else { "comfortable" },
        )
    }
}

fn load(file: Option<&Path>, expected: &str) -> bool {
    file.and_then(|file| fs::read_to_string(file).ok())
        .is_some_and(|value| value.trim() == expected)
}

fn save(file: Option<&Path>, value: &str) -> Result<()> {
    let file = file.context("No configuration directory")?;
    fs::create_dir_all(file.parent().context("No configuration directory")?)?;
    fs::write(file, value)?;
    Ok(())
}
