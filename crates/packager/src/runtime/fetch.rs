//! `aidex-packager fetch-runtime`: download the locked Oh My Pi files into a cache.
//!
//! A download is written next to its final name and takes that name only after its size
//! and SHA-256 matched the lock, so whatever the cache holds under a locked name was
//! accepted once. Every reader checks it again ([`check`]): the cache is an ordinary
//! directory that anything on the machine can change.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
};

use aidex_bundle::sha256_file;
use serde::Serialize;

use super::lock::{Pinned, RuntimeLock};
use crate::{cli::FetchRuntimeArgs, error::PackagerError};

/// Tries per file when the connection fails. Wrong content is never retried.
const ATTEMPTS: u32 = 3;
const BUFFER_BYTES: usize = 256 * 1024;

#[derive(Debug, Serialize)]
pub struct FetchReport {
    pub component: String,
    pub version: String,
    /// Directory that now holds the verified files.
    pub dir: PathBuf,
    pub files: Vec<FetchedFile>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct FetchedFile {
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// `false` when a verified copy was already in the cache.
    pub downloaded: bool,
}

/// Where downloads come from (`curl`, or fixtures in tests).
pub trait Source {
    /// The body of `url`. A failed transfer must surface as a read error, not as an
    /// early end of file.
    fn open(&mut self, url: &str) -> io::Result<Box<dyn Read>>;
}

pub fn run(args: &FetchRuntimeArgs) -> Result<FetchReport, PackagerError> {
    let lock = RuntimeLock::omp()?;
    let platforms: Vec<&str> = if args.all {
        lock.platforms()
    } else {
        args.platform.iter().map(String::as_str).collect()
    };
    fetch(&lock, &platforms, &args.cache, &mut Curl)
}

/// Bring the files for `platforms` and every license text into `cache`.
pub fn fetch(
    lock: &RuntimeLock,
    platforms: &[&str],
    cache: &Path,
    source: &mut dyn Source,
) -> Result<FetchReport, PackagerError> {
    let mut wanted: Vec<Pinned<'_>> = lock.texts().collect();
    for platform in platforms {
        wanted.push(lock.asset(platform)?.pinned());
    }
    let dir = cache_dir(cache, lock);
    fs::create_dir_all(&dir).map_err(|error| {
        PackagerError::io(format_args!("cannot create `{}`", dir.display()), error)
    })?;
    let mut files = Vec::new();
    for pinned in wanted {
        let downloaded = check(&dir, &pinned).is_err();
        if downloaded {
            download(&dir, &pinned, source)?;
        }
        files.push(FetchedFile {
            file: pinned.file.to_owned(),
            size: pinned.size,
            sha256: pinned.sha256.to_owned(),
            downloaded,
        });
    }
    Ok(FetchReport {
        component: lock.component.clone(),
        version: lock.version.clone(),
        dir,
        files,
    })
}

/// `<cache>/<component>/<version>/`.
pub fn cache_dir(cache: &Path, lock: &RuntimeLock) -> PathBuf {
    cache.join(&lock.component).join(&lock.version)
}

/// Check the file cached for `pinned` in `dir` and return its path.
pub fn check(dir: &Path, pinned: &Pinned<'_>) -> Result<PathBuf, PackagerError> {
    let path = dir.join(pinned.file);
    let metadata = fs::metadata(&path).map_err(|error| {
        PackagerError::io(format_args!("cannot read `{}`", path.display()), error)
    })?;
    if metadata.len() != pinned.size {
        return Err(wrong_size(pinned, metadata.len()));
    }
    let (sha256, size) = sha256_file(&path).map_err(|error| {
        PackagerError::io(format_args!("cannot read `{}`", path.display()), error)
    })?;
    accept(pinned, size, &sha256)?;
    Ok(path)
}

/// Compare what was read with the lock.
pub fn accept(pinned: &Pinned<'_>, size: u64, sha256: &str) -> Result<(), PackagerError> {
    if size != pinned.size {
        return Err(wrong_size(pinned, size));
    }
    if sha256 != pinned.sha256 {
        return Err(PackagerError::new(format!(
            "`{}` has sha256 {sha256}, but the lock file expects {}",
            pinned.file, pinned.sha256
        )));
    }
    Ok(())
}

fn wrong_size(pinned: &Pinned<'_>, size: u64) -> PackagerError {
    PackagerError::new(format!(
        "`{}` is {size} bytes, but the lock file expects {}",
        pinned.file, pinned.size
    ))
}

fn download(dir: &Path, pinned: &Pinned<'_>, source: &mut dyn Source) -> Result<(), PackagerError> {
    let partial = dir.join(format!(".{}.{}.partial", pinned.file, std::process::id()));
    let mut attempt = 1;
    let result = loop {
        eprintln!(
            "aidex-packager: downloading {} ({} bytes)",
            pinned.url, pinned.size
        );
        match transfer(&partial, pinned, source) {
            Ok(()) => break verify_and_place(&partial, dir, pinned),
            Err(error) if attempt < ATTEMPTS => {
                eprintln!("aidex-packager: download failed ({error}); trying again");
                attempt += 1;
            }
            Err(error) => {
                break Err(PackagerError::io(
                    format_args!("cannot download `{}`", pinned.url),
                    error,
                ));
            }
        }
    };
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Copy the body into `partial`, stopping one byte past the locked size.
fn transfer(partial: &Path, pinned: &Pinned<'_>, source: &mut dyn Source) -> io::Result<()> {
    let mut body = source.open(pinned.url)?.take(pinned.size + 1);
    let mut file = File::create(partial)?;
    let mut buffer = vec![0_u8; BUFFER_BYTES];
    loop {
        match body.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => file.write_all(&buffer[..read])?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    file.sync_all()
}

/// The digest is computed from the file that is about to take the locked name, so a
/// write error between network and disk is caught as well.
fn verify_and_place(partial: &Path, dir: &Path, pinned: &Pinned<'_>) -> Result<(), PackagerError> {
    let (sha256, size) = sha256_file(partial).map_err(|error| {
        PackagerError::io(format_args!("cannot read `{}`", partial.display()), error)
    })?;
    if size > pinned.size {
        return Err(PackagerError::new(format!(
            "`{}` is larger than the {} bytes the lock file expects",
            pinned.url, pinned.size
        )));
    }
    accept(pinned, size, &sha256)?;
    let path = dir.join(pinned.file);
    fs::rename(partial, &path).map_err(|error| {
        PackagerError::io(format_args!("cannot write `{}`", path.display()), error)
    })
}

/// Downloads through the system `curl`, which already knows the machine's proxy and
/// certificate settings and exists on every platform bundles are built on.
struct Curl;

impl Source for Curl {
    fn open(&mut self, url: &str) -> io::Result<Box<dyn Read>> {
        let mut child = Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--proto", "=https", "--proto-redir", "=https"])
            .args(["--max-redirs", "5", "--connect-timeout", "30"])
            // Give up on a stalled transfer instead of hanging.
            .args(["--speed-limit", "1024", "--speed-time", "60"])
            .args(["--url", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| io::Error::new(error.kind(), format!("cannot run curl: {error}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("curl has no output"))?;
        Ok(Box::new(CurlBody { child, stdout }))
    }
}

struct CurlBody {
    child: Child,
    stdout: ChildStdout,
}

impl Read for CurlBody {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.stdout.read(buffer)?;
        if read == 0 && !buffer.is_empty() {
            let status = self.child.wait()?;
            if !status.success() {
                return Err(io::Error::other(format!("curl stopped with {status}")));
            }
        }
        Ok(read)
    }
}

impl Drop for CurlBody {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::lock::tests::sample_lock;
    use std::collections::BTreeMap;

    /// Serves fixed bodies; a body may end in a read error.
    #[derive(Default)]
    struct Fixture {
        bodies: BTreeMap<String, Vec<u8>>,
        /// Transfers that break off before one succeeds.
        failures: u32,
        opened: Vec<String>,
    }

    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("connection reset"))
        }
    }

    impl Source for Fixture {
        fn open(&mut self, url: &str) -> io::Result<Box<dyn Read>> {
            let name = url.rsplit('/').next().unwrap().to_owned();
            self.opened.push(name.clone());
            let body = self.bodies[&name].clone();
            if self.failures > 0 {
                self.failures -= 1;
                let half = body.len() / 2;
                return Ok(Box::new(
                    io::Cursor::new(body[..half].to_vec()).chain(Broken),
                ));
            }
            Ok(Box::new(io::Cursor::new(body)))
        }
    }

    fn fixture() -> Fixture {
        let bodies = [
            ("omp-linux-x64", "omp linux-x64"),
            ("omp-windows-x64", "omp windows-x64"),
            ("LICENSE", "text omp"),
            ("THIRD-PARTY-NOTICES.txt", "text omp-third-party"),
            ("BUN-LICENSE.md", "text bun"),
        ];
        Fixture {
            bodies: bodies
                .map(|(name, body)| (name.to_owned(), body.as_bytes().to_vec()))
                .into(),
            ..Fixture::default()
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn locked_files_are_downloaded_once_and_then_served_from_the_cache() {
        let cache = tempfile::tempdir().unwrap();
        let lock = sample_lock();
        let mut source = fixture();
        let report = fetch(&lock, &["linux-x64"], cache.path(), &mut source).unwrap();
        assert_eq!(report.dir, cache.path().join("omp").join("1.2.3"));
        let expected = [
            "BUN-LICENSE.md",
            "LICENSE",
            "THIRD-PARTY-NOTICES.txt",
            "omp-linux-x64",
        ];
        assert_eq!(names(&report.dir), expected);
        assert!(report.files.iter().all(|file| file.downloaded));

        // Nothing is opened for a complete cache, so the second run works offline.
        let mut offline = Fixture::default();
        let report = fetch(&lock, &["linux-x64"], cache.path(), &mut offline).unwrap();
        assert!(report.files.iter().all(|file| !file.downloaded));
        assert!(offline.opened.is_empty());

        // Another platform adds only its own executable.
        let mut source = fixture();
        fetch(&lock, &["windows-x64"], cache.path(), &mut source).unwrap();
        assert_eq!(source.opened, ["omp-windows-x64"]);
    }

    #[test]
    fn a_download_that_differs_from_the_lock_leaves_nothing_behind() {
        let cases: [(&str, &[u8]); 4] = [
            ("one flipped byte", b"omp linux-X64"),
            ("cut short", b"omp linux"),
            ("too long", b"omp linux-x64 and more than was promised"),
            ("empty", b""),
        ];
        for (case, body) in cases {
            let cache = tempfile::tempdir().unwrap();
            let mut source = fixture();
            source.bodies.insert("omp-linux-x64".into(), body.to_vec());
            let error =
                fetch(&sample_lock(), &["linux-x64"], cache.path(), &mut source).unwrap_err();
            assert!(
                error.to_string().contains("omp-linux-x64"),
                "{case}: {error}"
            );
            let left = names(&cache_dir(cache.path(), &sample_lock()));
            assert!(
                left.iter().all(|name| !name.contains("omp-linux")),
                "{case}: {left:?}"
            );
            // Wrong content is refused at once instead of being requested again.
            let asked = source.opened.iter().filter(|name| *name == "omp-linux-x64");
            assert_eq!(asked.count(), 1, "{case}");
        }
    }

    #[test]
    fn a_damaged_cache_entry_is_replaced_only_by_a_verified_download() {
        let cache = tempfile::tempdir().unwrap();
        let lock = sample_lock();
        let dir = cache_dir(cache.path(), &lock);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("omp-linux-x64");
        fs::write(&path, "omp linux-X64").unwrap();
        let mut wrong = fixture();
        wrong
            .bodies
            .insert("omp-linux-x64".into(), b"omp linux-Y64".to_vec());
        fetch(&lock, &["linux-x64"], cache.path(), &mut wrong).unwrap_err();
        assert_eq!(fs::read_to_string(&path).unwrap(), "omp linux-X64");

        let report = fetch(&lock, &["linux-x64"], cache.path(), &mut fixture()).unwrap();
        assert!(report.files.iter().any(|file| file.file == "omp-linux-x64"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "omp linux-x64");
    }

    #[test]
    fn a_broken_connection_is_retried_a_few_times_and_never_kept() {
        let cache = tempfile::tempdir().unwrap();
        let lock = sample_lock();
        let mut source = fixture();
        source.failures = ATTEMPTS - 1;
        fetch(&lock, &["linux-x64"], cache.path(), &mut source).unwrap();

        let cache = tempfile::tempdir().unwrap();
        let mut source = fixture();
        source.failures = u32::MAX;
        let error = fetch(&lock, &["linux-x64"], cache.path(), &mut source).unwrap_err();
        assert!(error.to_string().contains("connection reset"), "{error}");
        assert!(names(&cache_dir(cache.path(), &lock)).is_empty());
    }
}
