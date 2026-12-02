//! Where the app keeps its files.
//!
//! One module owns the app's identifier and the paths derived from it, so the graph index, the
//! activity log and the settings file cannot drift apart.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use sha2::{Digest, Sha256};

const QUALIFIER: &str = "com";
const ORGANIZATION: &str = "zhaochunqi";
const APPLICATION: &str = "logseq-todo";

/// The app's directories: `com.zhaochunqi.logseq-todo` everywhere.
pub fn dirs() -> Option<ProjectDirs> {
    // Windows joins the organization and the application name with a separator and drops the
    // qualifier, which would spell the identifier as the two directories `zhaochunqi\logseq-todo`.
    // Handing it the whole name as one path component keeps a single directory on every platform.
    #[cfg(target_os = "windows")]
    return ProjectDirs::from_path(PathBuf::from(format!(
        "{QUALIFIER}.{ORGANIZATION}.{APPLICATION}"
    )));
    #[cfg(not(target_os = "windows"))]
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
    ///
    /// Windows once spelled it as `zhaochunqi\logseq-todo`, two directories over
    /// `%LOCALAPPDATA%`; every path below must carry the identifier as a single component.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn keeps_the_identifier_as_one_directory() {
        let identifier = "com.zhaochunqi.logseq-todo";
        let dirs = dirs().unwrap();
        for path in [dirs.cache_dir(), dirs.data_local_dir(), dirs.config_dir()] {
            assert!(
                path.components()
                    .any(|component| component.as_os_str().to_str() == Some(identifier)),
                "{} does not carry {identifier} as one directory",
                path.display()
            );
        }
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
