//! The graph opened last, reopened when the app starts without one.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

pub fn load() -> Option<PathBuf> {
    load_at(&logseq_todo::paths::last_graph()?)
}

/// The saved graph, unless it has since been moved or deleted.
fn load_at(file: &Path) -> Option<PathBuf> {
    let root = PathBuf::from(fs::read_to_string(file).ok()?);
    root.is_dir().then_some(root)
}

pub fn save(root: &Path) -> Result<()> {
    save_at(
        &logseq_todo::paths::last_graph().context("No configuration directory")?,
        root,
    )
}

fn save_at(file: &Path, root: &Path) -> Result<()> {
    let root = root.to_str().context("The graph path is not valid UTF-8")?;
    fs::create_dir_all(file.parent().context("No configuration directory")?)?;
    fs::write(file, root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopens_the_saved_graph() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config/last-graph");
        let root = tmp.path().join("graph");
        fs::create_dir(&root).unwrap();

        assert_eq!(load_at(&file), None);
        save_at(&file, &root).unwrap();
        assert_eq!(load_at(&file), Some(root.clone()));

        fs::remove_dir(&root).unwrap();
        assert_eq!(load_at(&file), None);
    }
}
