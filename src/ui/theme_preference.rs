use std::{fs, path::Path};

use anyhow::{Context as _, Result};

pub(super) fn load(file: Option<&Path>) -> bool {
    file.and_then(|file| fs::read_to_string(file).ok())
        .is_some_and(|value| value.trim() == "dark")
}

pub(super) fn save(file: Option<&Path>, dark: bool) -> Result<()> {
    let file = file.context("No configuration directory")?;
    fs::create_dir_all(file.parent().context("No configuration directory")?)?;
    fs::write(file, if dark { "dark" } else { "light" })?;
    Ok(())
}
