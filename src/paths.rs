//! Where the app keeps its files.
//!
//! One module owns the app's identifier and the paths derived from it, so the graph index, the
//! activity log and the settings file cannot drift apart.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use sha2::{Digest, Sha256};

/// The app's identifier: the macOS bundle id, and the directory name everywhere but Windows.
///
/// `packaging/identifier` holds the only copy. `script/bundle-mac` stamps it into the app's
/// `Info.plist`, and the updater demands it of a downloaded app before installing, so the signed
/// app and the directory the app writes to cannot drift apart.
pub fn identifier() -> &'static str {
    include_str!("../packaging/identifier").trim()
}

// Windows names an application `Company\Product`, which is the shape Windows users and tools
// expect. It never sees a bundle identifier, so the two names are free to differ.
#[cfg(target_os = "windows")]
const WINDOWS_COMPANY: &str = "XiaoLuTech";
#[cfg(target_os = "windows")]
const WINDOWS_PRODUCT: &str = "LogseqTodo";

/// The app's directories, named each platform's own way.
pub fn dirs() -> Option<ProjectDirs> {
    #[cfg(target_os = "windows")]
    return ProjectDirs::from_path(Path::new(WINDOWS_COMPANY).join(WINDOWS_PRODUCT));
    #[cfg(not(target_os = "windows"))]
    ProjectDirs::from_path(PathBuf::from(identifier()))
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

/// The SQLite sidecar holding machine-local coordination state for `root`.
///
/// This is state, not cache: `index()` may be deleted and rebuilt, but losing this file expires
/// every lease (ADR-0015). It therefore lives under `config_dir()`, keyed by the same `graph_key`.
pub fn sidecar(root: &Path) -> Option<PathBuf> {
    Some(
        dirs()?
            .config_dir()
            .join(format!("{}.state.sqlite", graph_key(root))),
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

/// The file holding every setting the settings window offers.
pub fn settings() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("config.json"))
}

/// The file holding the chosen language.
pub fn language() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("language"))
}

pub fn theme() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("theme"))
}

pub fn density() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("density"))
}

pub fn automatic_updates() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("automatic-updates"))
}

/// The file holding the graph opened last, which the app reopens at startup.
pub fn last_graph() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("last-graph"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one copy of the identifier, which the bundle and the updater also read.
    #[test]
    fn reads_the_identifier_from_packaging() {
        assert_eq!(identifier(), "com.zhaochunqi.logseq-todo");
    }

    /// Each platform names the app its own way, and every directory sits under that one name.
    #[test]
    fn names_the_app_each_platforms_way() {
        #[cfg(target_os = "windows")]
        let expected = Path::new("XiaoLuTech").join("LogseqTodo");
        #[cfg(not(target_os = "windows"))]
        let expected = PathBuf::from("com.zhaochunqi.logseq-todo");

        let dirs = dirs().unwrap();
        for path in [dirs.cache_dir(), dirs.data_local_dir(), dirs.config_dir()] {
            assert!(
                path.ancestors()
                    .any(|ancestor| ancestor.ends_with(&expected)),
                "{} is not under {}",
                path.display(),
                expected.display()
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
        let state = sidecar(root).unwrap();
        assert_eq!(state.extension().unwrap(), "sqlite");
        assert_eq!(
            state.file_stem().unwrap().to_string_lossy(),
            format!("{}.state", index.file_stem().unwrap().to_string_lossy())
        );
        assert!(state.starts_with(dirs().unwrap().config_dir()));
        assert!(language().unwrap().ends_with("language"));
    }
}
