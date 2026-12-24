//! Following long copies and hashes, and stopping them.

/// Told how many bytes were just copied or hashed: once with 0 when a file starts, then
/// after every block. Work that is told `false` stops with
/// [`BundleError::Cancelled`](crate::BundleError::Cancelled) and leaves what it wrote.
pub type Meter<'a> = &'a mut dyn FnMut(u64) -> bool;

/// Room an install needs besides the files of the bundle: launchers that are kept twice
/// for a moment, records, folders, and the partly filled last cluster of every file.
const SPACE_RESERVE: u64 = 64 * 1024 * 1024;

/// Free space a drive needs before a bundle of `bundle_bytes` is installed on it. The
/// versions that are already there stay, because one of them is the way back, so nothing
/// they use may be counted as free.
pub fn required_free_bytes(bundle_bytes: u64) -> u64 {
    bundle_bytes.saturating_add(SPACE_RESERVE)
}
