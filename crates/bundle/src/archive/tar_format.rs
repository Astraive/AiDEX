//! `.tar.gz` writing and extraction.

use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom},
    path::Path,
};

use flate2::{Compression, GzBuilder, read::GzDecoder};
use tar::{Archive, Builder, EntryType, Header};

use super::{ExtractLimits, Extractor, Member, Visitor, too_many_entries, unsafe_entry};
use crate::BundleError;

pub(super) fn write(
    out: &Path,
    root: &str,
    members: &[Member],
    mtime: u64,
) -> Result<(), BundleError> {
    let error = |what: &str, error: std::io::Error| {
        BundleError::Archive(format!(
            "cannot write `{}` ({what}): {error}",
            out.display()
        ))
    };
    let file = File::create(out)
        .map_err(|e| BundleError::io(format!("cannot create `{}`", out.display()), e))?;
    // No file name and a zero timestamp in the gzip header; OS byte is "unknown".
    let encoder = GzBuilder::new()
        .mtime(0)
        .operating_system(255)
        .write(BufWriter::new(file), Compression::best());
    let mut builder = Builder::new(encoder);
    let header = |size: u64, mode: u32, kind: EntryType| {
        let mut header = Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(size);
        header.set_mode(mode);
        header.set_mtime(mtime);
        header.set_uid(0);
        header.set_gid(0);
        header
    };
    let mut directory = header(0, 0o755, EntryType::Directory);
    builder
        .append_data(&mut directory, format!("{root}/"), std::io::empty())
        .map_err(|e| error(root, e))?;
    for member in members {
        let input = File::open(&member.source).map_err(|e| {
            BundleError::io(format!("cannot read `{}`", member.source.display()), e)
        })?;
        let size = input
            .metadata()
            .map_err(|e| BundleError::io(format!("cannot read `{}`", member.source.display()), e))?
            .len();
        let mut entry = header(size, member.mode, EntryType::Regular);
        builder
            .append_data(&mut entry, &member.name, BufReader::new(input))
            .map_err(|e| error(&member.name, e))?;
    }
    let encoder = builder.into_inner().map_err(|e| error("tar trailer", e))?;
    let writer = encoder.finish().map_err(|e| error("gzip trailer", e))?;
    let file = writer
        .into_inner()
        .map_err(|e| error("flush", std::io::Error::other(e.error().to_string())))?;
    file.sync_all()
        .map_err(|e| BundleError::io(format!("cannot sync `{}`", out.display()), e))
}

/// The size of the tar file inside, from the last four bytes of the gzip file. They hold
/// it modulo 4 GiB, but nothing is unpacked to less than its packed size.
pub(super) fn unpacked_bytes(archive: &Path) -> Option<u64> {
    let mut file = File::open(archive).ok()?;
    let packed = file.metadata().ok()?.len();
    let mut size = [0_u8; 4];
    file.seek(SeekFrom::End(-4)).ok()?;
    file.read_exact(&mut size).ok()?;
    Some(packed.max(u32::from_le_bytes(size).into()))
}

/// Read the files in the order of the archive, which has no index.
pub(super) fn visit_files(
    archive: &Path,
    limits: &ExtractLimits,
    visit: Visitor<'_>,
) -> Result<(), BundleError> {
    let file = File::open(archive)
        .map_err(|e| BundleError::io(format!("cannot open `{}`", archive.display()), e))?;
    // Skipping a file unpacks it as well, so an archive without an end must have one here.
    let unpacked = GzDecoder::new(BufReader::new(file)).take(limits.max_total_bytes);
    let mut tar = Archive::new(unpacked);
    let result = visit_entries(&mut tar, limits, visit);
    if result.is_err() && tar.into_inner().limit() == 0 {
        // It is not damaged; the rest of it was not read.
        return Err(BundleError::ArchiveLimit(format!(
            "it unpacks to more than {} bytes",
            limits.max_total_bytes
        )));
    }
    result
}

fn visit_entries<R: Read>(
    tar: &mut Archive<R>,
    limits: &ExtractLimits,
    visit: Visitor<'_>,
) -> Result<(), BundleError> {
    let corrupt = |e: std::io::Error| BundleError::Archive(format!("corrupt entry: {e}"));
    for (index, entry) in tar.entries().map_err(corrupt)?.enumerate() {
        if index >= limits.max_entries {
            return Err(too_many_entries(limits));
        }
        let mut entry = entry.map_err(corrupt)?;
        if entry.header().entry_type() != EntryType::Regular {
            continue;
        }
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let size = entry.size();
        if !visit(&name, size, &mut entry)? {
            break;
        }
    }
    Ok(())
}

pub(super) fn extract(archive: &Path, sink: &mut Extractor<'_>) -> Result<(), BundleError> {
    let file = File::open(archive)
        .map_err(|e| BundleError::io(format!("cannot open `{}`", archive.display()), e))?;
    let mut tar = Archive::new(GzDecoder::new(BufReader::new(file)));
    let entries = tar
        .entries()
        .map_err(|e| BundleError::Archive(format!("`{}`: {e}", archive.display())))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| BundleError::Archive(format!("corrupt entry: {e}")))?;
        let name = String::from_utf8(entry.path_bytes().into_owned())
            .map_err(|_| BundleError::Archive("an entry name is not valid UTF-8".into()))?;
        match entry.header().entry_type() {
            EntryType::Directory => sink.directory(&name)?,
            EntryType::Regular | EntryType::Continuous => {
                let size = entry.size();
                sink.file(&name, size, &mut entry)?;
            }
            other => {
                return Err(unsafe_entry(
                    &name,
                    format!(
                        "unsupported entry type {other:?}; links and special files are not allowed in bundles"
                    ),
                ));
            }
        }
    }
    Ok(())
}
