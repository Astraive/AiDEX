//! Creating folders on a drive, and never in the place where a drive was.
//!
//! When a drive is removed, the folder it was mounted in can stay, empty and writable. A
//! path of the drive then leads to the disk of the computer, and creating all folders of
//! such a path would leave them, and what is written to them, on that disk. An empty
//! folder has none of the folders of the drive, though, so it is enough to create each
//! folder only in one that is there, and to look for the drive before creating one at its
//! top.

use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

use aidex_drive::{DriveError, DrivePaths, MANIFEST_FILE_NAME};

use crate::BundleError;

/// The folder `dir` of a drive ([`DrivePaths::ensure_dir`]), created if it is missing while
/// the drive is there. Fails with [`DriveError::MissingManifest`] where the drive was. For
/// folders inside one that must be there already, [`create_dirs_below`] is the safer one.
pub fn ensure_drive_dir(paths: &DrivePaths, dir: &Path) -> Result<PathBuf, BundleError> {
    if is_there(paths.root(), dir) {
        return Ok(dir.to_path_buf());
    }
    let manifest = paths.root().join(MANIFEST_FILE_NAME);
    match fs::symlink_metadata(&manifest) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Err(DriveError::MissingManifest(manifest).into())
        }
        _ => Ok(paths.ensure_dir(dir)?),
    }
}

/// Whether `dir` is a folder below `root` that no link is on the way to.
fn is_there(root: &Path, dir: &Path) -> bool {
    let Ok(relative) = dir.strip_prefix(root) else {
        return false;
    };
    let mut folder = root.to_path_buf();
    relative.components().all(|part| {
        folder.push(part);
        matches!(part, Component::Normal(_)) && matches!(is_folder(&folder), Ok(true))
    }) && folder != root
}

/// Create the folders of `relative` below `base`, as far as they are missing, and return
/// the last one. `base` itself is never created: if the drive it is on is gone, this fails
/// and creates nothing. A link or a file in the place of a folder is refused
/// ([`DriveError::UnsafeComponent`]).
pub fn create_dirs_below(base: &Path, relative: &Path) -> Result<PathBuf, BundleError> {
    let mut folder = base.to_path_buf();
    for part in relative.components() {
        match part {
            Component::Normal(name) => folder.push(name),
            Component::CurDir => continue,
            _ => return Err(DriveError::UnmanagedPath(relative.to_path_buf()).into()),
        }
        if is_folder(&folder)? {
            continue;
        }
        match fs::create_dir(&folder) {
            Ok(()) => {}
            // Someone else was faster.
            Err(error) if error.kind() == ErrorKind::AlreadyExists && is_folder(&folder)? => {}
            Err(error) => {
                return Err(BundleError::io(
                    format!("cannot create `{}`", folder.display()),
                    error,
                ));
            }
        }
    }
    Ok(folder)
}

/// Whether there is a folder at `path`. Fails for anything else that is there.
fn is_folder(path: &Path) -> Result<bool, BundleError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(DriveError::UnsafeComponent(path.to_path_buf()).into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(BundleError::io(
            format!("cannot inspect `{}`", path.display()),
            error,
        )),
    }
}

#[cfg(test)]
mod tests {
    use aidex_drive::{InitOptions, init_with};

    use super::*;

    fn drive() -> (tempfile::TempDir, DrivePaths) {
        let root = tempfile::tempdir().unwrap();
        let options = InitOptions {
            require_removable: false,
        };
        init_with(root.path(), options).unwrap();
        let paths = DrivePaths::open(root.path()).unwrap();
        (root, paths)
    }

    /// The drive is gone, and the folder it was mounted in is there and empty.
    fn unplug(paths: &DrivePaths) {
        fs::remove_dir_all(paths.root()).unwrap();
        fs::create_dir(paths.root()).unwrap();
    }

    fn is_empty(folder: &Path) -> bool {
        fs::read_dir(folder).unwrap().next().is_none()
    }

    #[test]
    fn folders_are_created_on_a_drive_and_not_where_it_was() {
        let (_root, paths) = drive();
        let wanted = [
            paths.app(),
            paths.runtime_state(),
            paths.runtime_state().join("jobs"),
        ];
        for dir in &wanted {
            for time in ["created", "there"] {
                assert_eq!(&ensure_drive_dir(&paths, dir).unwrap(), dir, "{time}");
                assert!(dir.is_dir(), "{time}");
            }
        }
        let below = Path::new("versions/./0.1.0/bin");
        let bin = create_dirs_below(&paths.app(), below).unwrap();
        assert_eq!(bin, paths.app().join("versions").join("0.1.0").join("bin"));
        assert!(bin.is_dir());
        assert_eq!(create_dirs_below(&paths.app(), below).unwrap(), bin);

        unplug(&paths);
        for dir in &wanted {
            assert!(matches!(
                ensure_drive_dir(&paths, dir),
                Err(BundleError::Drive(DriveError::MissingManifest(_)))
            ));
        }
        assert!(matches!(
            create_dirs_below(&paths.app(), below),
            Err(BundleError::Io { error, .. }) if error.kind() == ErrorKind::NotFound
        ));
        assert!(is_empty(paths.root()));
    }

    #[test]
    fn a_file_a_link_or_another_folder_is_not_taken_for_one_of_the_drive() {
        let (root, paths) = drive();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(paths.app().join("file"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(elsewhere.path(), paths.app().join("link")).unwrap();
        for name in [
            "file",
            #[cfg(unix)]
            "link",
        ] {
            for path in [name.to_owned(), format!("{name}/inside")] {
                assert!(matches!(
                    create_dirs_below(&paths.app(), Path::new(&path)),
                    Err(BundleError::Drive(DriveError::UnsafeComponent(at))) if at.ends_with(name)
                ));
                assert!(ensure_drive_dir(&paths, &paths.app().join(&path)).is_err());
            }
        }
        let outside = elsewhere.path().join("outside");
        for path in [Path::new("../outside"), &outside] {
            assert!(create_dirs_below(&paths.app(), path).is_err());
        }
        let above = paths.app().join("..").join("..");
        for path in [&outside, root.path(), &above] {
            assert!(ensure_drive_dir(&paths, path).is_err(), "{path:?}");
        }
        assert!(is_empty(elsewhere.path()));
        assert!(!root.path().join("outside").exists());
    }
}
