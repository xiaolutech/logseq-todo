//! Where the app keeps its files.
//!
//! One module owns the app's identifier and the paths derived from it, so the graph index, the
//! activity log and the settings file cannot drift apart.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use sha2::{Digest, Sha256};

const QUALIFIER: &str = "com";
const ORGANIZATION: &str = "xiaolutech";
const APPLICATION: &str = "logseq-todo";

/// The app's directories: `com.xiaolutech.logseq-todo` on macOS.
pub fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from(QUALIFIER, ORGANIZATION, APPLICATION)
}

/// A file stem unique to `root`, so each graph owns its index and activity log.
fn graph_key(root: &Path) -> String {
    hex::encode(Sha256::digest(root.as_os_str().as_encoded_bytes()))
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

pub fn automatic_updates() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("automatic-updates"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identifier users see as a directory name and as the bundle id.
    #[cfg(target_os = "macos")]
    #[test]
    fn uses_the_expected_identifier_on_macos() {
        let dirs = dirs().unwrap();
        assert!(
            dirs.data_local_dir()
                .ends_with("com.xiaolutech.logseq-todo")
        );
        assert!(dirs.cache_dir().ends_with("com.xiaolutech.logseq-todo"));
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
}
