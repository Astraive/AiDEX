//! Crash-safe file helpers: synced copies, atomic replacement, and directory fsync.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{BundleError, Meter};

const COPY_BUFFER_BYTES: usize = 256 * 1024;
/// How much a copy writes before it waits for the drive. Without this a slow drive takes
/// everything into memory at once and does the work when nobody can follow or stop it.
const SYNC_EVERY_BYTES: u64 = 16 * 1024 * 1024;

/// A unique sibling path for temporary data (`.<name>.<tag>-<pid>-<nanos>`).
pub(crate) fn temp_sibling(path: &Path, tag: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    path.with_file_name(format!(".{name}.{tag}-{}-{nanos}", process::id()))
}

/// Replace `path` with `bytes`: write a temporary sibling, fsync it, rename it over
/// `path`, then fsync the directory (best effort). Readers see old or new content.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), BundleError> {
    write_atomic_with(path, bytes, &mut |_| Ok(()))
}

/// [`write_atomic`] that calls `before_rename` with the synced temporary file just
/// before it is renamed over `path`. An error from the hook leaves the temporary file
/// in place (as a crash at that point would) and is returned; fault-injection tests
/// use it to simulate torn writes.
pub fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    before_rename: &mut dyn FnMut(&Path) -> Result<(), BundleError>,
) -> Result<(), BundleError> {
    let temporary = temp_sibling(path, "tmp");
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(BundleError::io(
            format!("cannot write `{}`", path.display()),
            error,
        ));
    }
    before_rename(&temporary)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(BundleError::io(
            format!("cannot write `{}`", path.display()),
            error,
        ));
    }
    if let Some(parent) = path.parent() {
        sync_dir(parent);
    }
    Ok(())
}

/// Temporary siblings of `file_name` in `dir` left behind by interrupted
/// [`write_atomic`] calls (`.<file_name>.<tag>-<pid>-<nanos>`).
pub fn stale_temporaries(dir: &Path, file_name: &str) -> io::Result<Vec<PathBuf>> {
    let prefix = format!(".{file_name}.");
    let mut found = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let is_temporary = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&prefix));
        if is_temporary && entry.file_type()?.is_file() {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// The file at a path, locked for one process until it is dropped. The operating
/// system releases it when the process ends, so an interrupted run holds nothing. The
/// file itself stays.
#[derive(Debug)]
pub struct FileLock(File);

impl FileLock {
    /// `None` while another process has it. A file system without locks is an error.
    pub fn try_new(path: &Path) -> io::Result<Option<Self>> {
        let file = Self::open(path)?;
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => Ok(Some(Self(file))),
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Wait until no other process has it.
    pub fn wait(path: &Path) -> io::Result<Self> {
        let file = Self::open(path)?;
        fs2::FileExt::lock_exclusive(&file)?;
        Ok(Self(file))
    }

    fn open(path: &Path) -> io::Result<File> {
        File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

/// Copy `source` to a new file `destination` (which must not exist), fsync it, and
/// apply the executable bit on Unix.
pub(crate) fn copy_synced(
    source: &Path,
    destination: &Path,
    executable: bool,
    meter: Meter<'_>,
) -> Result<(), BundleError> {
    let mut input = File::open(source).map_err(|error| cannot_copy(source, destination, error))?;
    copy_new(&mut input, source, destination, executable, meter).map(drop)
}

/// [`copy_synced`] of what `input`, opened at `source`, yields. Returns the number of bytes.
pub(crate) fn copy_new(
    input: &mut dyn Read,
    source: &Path,
    destination: &Path,
    executable: bool,
    meter: Meter<'_>,
) -> Result<u64, BundleError> {
    let failed = |error| cannot_copy(source, destination, error);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(failed)?;
    let copied = copy_metered(input, &mut output, meter, &failed, &failed)?;
    drop(output);
    set_executable(destination, executable).map_err(failed)?;
    Ok(copied)
}

pub(crate) fn cannot_copy(source: &Path, destination: &Path, error: io::Error) -> BundleError {
    BundleError::io(
        format!(
            "cannot copy `{}` to `{}`",
            source.display(),
            destination.display()
        ),
        error,
    )
}

/// Copy everything `input` yields to `output` and fsync it. A failure to read and one to
/// write are told apart, because only the second is about the drive.
pub(crate) fn copy_metered(
    input: &mut dyn Read,
    output: &mut File,
    meter: Meter<'_>,
    reading: &dyn Fn(io::Error) -> BundleError,
    writing: &dyn Fn(io::Error) -> BundleError,
) -> Result<u64, BundleError> {
    let mut buffer = vec![0_u8; COPY_BUFFER_BYTES];
    let (mut copied, mut unsynced) = (0_u64, 0_u64);
    let mut block = 0;
    loop {
        if !meter(block) {
            return Err(BundleError::Cancelled);
        }
        let read = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => {
                block = 0;
                continue;
            }
            Err(error) => return Err(reading(error)),
        };
        output.write_all(&buffer[..read]).map_err(writing)?;
        block = read as u64;
        copied += block;
        unsynced += block;
        if unsynced >= SYNC_EVERY_BYTES {
            output.sync_data().map_err(writing)?;
            unsynced = 0;
        }
    }
    output.sync_all().map_err(writing)?;
    Ok(copied)
}

/// Set mode 0755 (executable) or 0644 on Unix; no-op on Windows.
pub(crate) fn set_executable(path: &Path, executable: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, executable);
        Ok(())
    }
}

/// Flush directory metadata after a rename (Unix; best effort, no-op on Windows).
pub fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        let _ = File::open(dir).and_then(|handle| handle.sync_all());
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::InvalidData.into())
        }
    }

    fn copy(input: &mut dyn Read, output: &mut File, meter: Meter<'_>) -> Result<u64, String> {
        copy_metered(
            input,
            output,
            meter,
            &|error| BundleError::io("reading", error),
            &|error| BundleError::io("writing", error),
        )
        .map_err(|error| match error {
            BundleError::Io { context, error } => format!("{context}: {:?}", error.kind()),
            other => format!("{other:?}"),
        })
    }

    #[test]
    fn a_copy_reports_its_bytes_and_can_be_stopped_between_blocks() {
        let folder = tempfile::tempdir().unwrap();
        let content = vec![7_u8; COPY_BUFFER_BYTES * 2 + 10];
        let create = |name: &str| File::create(folder.path().join(name)).unwrap();
        let mut blocks = Vec::new();
        let copied = copy(
            &mut content.as_slice(),
            &mut create("whole"),
            &mut |bytes| {
                blocks.push(bytes);
                true
            },
        );
        assert_eq!(copied, Ok(content.len() as u64));
        let block = COPY_BUFFER_BYTES as u64;
        assert_eq!(blocks, [0, block, block, 10]);
        assert_eq!(fs::read(folder.path().join("whole")).unwrap(), content);

        let stopped = copy(&mut content.as_slice(), &mut create("part"), &mut |bytes| {
            bytes == 0
        });
        assert_eq!(stopped, Err("Cancelled".into()));
        assert_eq!(
            fs::metadata(folder.path().join("part")).unwrap().len(),
            block
        );
    }

    #[test]
    fn a_source_that_cannot_be_read_is_not_blamed_on_the_drive() {
        let mut output = tempfile::tempfile().unwrap();
        assert_eq!(
            copy(&mut Broken, &mut output, &mut |_| true),
            Err("reading: InvalidData".into())
        );
        #[cfg(target_os = "linux")]
        {
            let mut full = OpenOptions::new().write(true).open("/dev/full").unwrap();
            assert_eq!(
                copy(&mut &b"content"[..], &mut full, &mut |_| true),
                Err("writing: StorageFull".into())
            );
        }
    }
}
