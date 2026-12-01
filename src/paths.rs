//! Where the app keeps its files.
//!
//! One module owns the app's identifier and the paths derived from it, so the graph index, the
//! activity log and the settings file cannot drift apart.

use std::{
    fs,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use sha2::{Digest, Sha256};

const QUALIFIER: &str = "com";
const ORGANIZATION: &str = "zhaochunqi";
const APPLICATION: &str = "logseq-todo";

/// The app's directories: `com.zhaochunqi.logseq-todo` on macOS.
pub fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from(QUALIFIER, ORGANIZATION, APPLICATION)
}

/// The directories the app used before it dropped the `Xiaolutech` organization name.
fn legacy() -> Option<ProjectDirs> {
    ProjectDirs::from("com", "Xiaolutech", "Logseq Todo")
}

/// A file stem unique to `root`, so each graph owns its index and activity log.
fn graph_key(root: &Path) -> String {
    format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()))
}

/// The SQLite index `TaskStore::open` keeps for `root`.
pub fn index(root: &Path) -> Option<PathBuf> {
    Some(
        dirs()?
            .cache_dir()
            .join(format!("{}.sqlite", graph_key(root))),
    )
}

/// The activity log kept for `root`.
pub fn activity(root: &Path) -> Option<PathBuf> {
    Some(
        dirs()?
            .data_local_dir()
            .join(format!("{}.activity", graph_key(root))),
    )
}

/// The file holding the chosen language.
pub fn language() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("language"))
}

/// Moves data written under the old identifier into the current directories.
///
/// Called once at startup. The cache is left alone: it is derived from the Markdown graph and
/// rebuilding it costs one scan, so carrying it across a rename is not worth the risk.
pub fn migrate_legacy() {
    let (Some(dirs), Some(legacy)) = (dirs(), legacy()) else {
        return;
    };
    for (old, new) in [
        (legacy.data_local_dir(), dirs.data_local_dir()),
        (legacy.config_dir(), dirs.config_dir()),
    ] {
        move_directory(old, new);
    }
}

fn move_directory(old: &Path, new: &Path) {
    if old == new || new.exists() || !old.exists() {
        return;
    }
    if let Some(parent) = new.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::rename(old, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bundle identifier, application-support directory and cache directory users can see.
    #[cfg(target_os = "macos")]
    #[test]
    fn uses_the_expected_identifier_on_macos() {
        let dirs = dirs().unwrap();
        assert!(
            dirs.data_local_dir()
                .ends_with("com.zhaochunqi.logseq-todo")
        );
        assert!(dirs.cache_dir().ends_with("com.zhaochunqi.logseq-todo"));
        assert!(!dirs.cache_dir().to_string_lossy().contains("Xiaolutech"));
    }

    #[test]
    fn each_graph_gets_its_own_stable_key() {
        let first = Path::new("/graphs/work");
        let second = Path::new("/graphs/home");
        assert_eq!(graph_key(first), graph_key(first));
        assert_ne!(graph_key(first), graph_key(second));
        assert_eq!(index(first).unwrap(), index(first).unwrap());
    }

    #[test]
    fn derived_paths_share_the_key_and_keep_their_extension() {
        let root = Path::new("/graphs/work");
        let index = index(root).unwrap();
        let activity = activity(root).unwrap();
        assert_eq!(index.extension().unwrap(), "sqlite");
        assert_eq!(activity.extension().unwrap(), "activity");
        assert_eq!(index.file_stem(), activity.file_stem());
        assert!(language().unwrap().ends_with("language"));
    }

    #[test]
    fn moving_legacy_data_leaves_an_existing_directory_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("activity"), "kept").unwrap();
        move_directory(&old, &new);
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(new.join("activity")).unwrap(), "kept");

        fs::create_dir(&old).unwrap();
        fs::write(old.join("stale"), "ignored").unwrap();
        move_directory(&old, &new);
        assert!(old.exists());
        assert!(!new.join("stale").exists());
    }
}
