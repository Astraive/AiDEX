//! The package Setup installs: the one that came with it, or a file the user chose.

use crate::{error::SetupError, target::display_path};
use aidex_bundle::{SignatureState, Target as Host};
use aidex_core::ServiceErrorCode;
use aidex_drive::DrivePaths;
use aidex_updater::{PackageInfo, UpdateError, UpdateSource, UpdaterConfig};
use serde::Serialize;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

/// `find_package` / `choose_package`: a package and whether it can be installed. A package
/// that is refused has an error instead of details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackageReport {
    pub path: String,
    /// The name of the file or folder.
    pub name: String,
    pub details: Option<PackageDetails>,
    pub error: Option<SetupError>,
}

/// What the signed `bundle.json` of a package says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackageDetails {
    pub version: String,
    pub created_at: String,
    /// Whose signature it has.
    pub signer: String,
    pub signer_key_id: String,
    /// The size of all its files.
    pub installed_bytes: u64,
    /// The free space an install needs.
    pub required_bytes: u64,
    /// It has the desktop app, not only the command line.
    pub desktop: bool,
}

impl From<&PackageInfo> for PackageDetails {
    fn from(info: &PackageInfo) -> Self {
        let (signer, signer_key_id) = match &info.candidate.signature {
            SignatureState::Verified {
                key_id, key_name, ..
            } => (key_name.clone(), key_id.clone()),
            // `UpdaterConfig::inspect` refuses these.
            SignatureState::UnsignedAllowed => Default::default(),
        };
        Self {
            version: info.candidate.version.clone(),
            created_at: info.candidate.created_at.as_str().to_owned(),
            signer,
            signer_key_id,
            installed_bytes: info.installed_bytes,
            required_bytes: info.required_free_bytes,
            desktop: info.desktop,
        }
    }
}

/// Look at the package at `path` without writing anything.
pub fn report(path: &Path, config: &UpdaterConfig) -> PackageReport {
    let inspected = inspect(path, config, None);
    PackageReport {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().map_or_else(
            || display_path(path),
            |name| name.to_string_lossy().into_owned(),
        ),
        details: inspected.as_ref().ok().map(PackageDetails::from),
        error: inspected.err(),
    }
}

/// Read what the package at `path` says and check its signature, also against the keys that
/// `drive` revoked.
pub fn inspect(
    path: &Path,
    config: &UpdaterConfig,
    drive: Option<&DrivePaths>,
) -> Result<PackageInfo, SetupError> {
    let host = Host::host().ok_or(UpdateError::UnsupportedHost)?;
    let source = UpdateSource::from_path(path)?;
    config.inspect(&source, host, drive).map_err(|error| {
        if error.reason() == "invalid_source" {
            return SetupError::new(
                ServiceErrorCode::InvalidArgument,
                "not_a_package",
                "This file is not an AiDEX package, or it is damaged.",
            )
            .detailed(error.to_string());
        }
        let message = match &error {
            UpdateError::WrongTarget { expected, found } => Some(format!(
                "This package is for {}, but this computer needs one for {}.",
                computer(*found),
                computer(*expected)
            )),
            _ => None,
        };
        let mut refused = SetupError::from(error);
        if let Some(message) = message {
            refused.message = message;
        }
        refused
    })
}

fn computer(target: Host) -> &'static str {
    match target {
        Host::WindowsX64 => "Windows (x64)",
        Host::LinuxX64 => "Linux (x64)",
        Host::LinuxArm64 => "Linux (ARM64)",
        Host::MacosArm64 => "Mac (Apple silicon)",
        Host::MacosX64 => "Mac (Intel)",
    }
}

/// The package that came with Setup, which runs as `program`; `None` if there is none.
pub fn find(program: &Path, config: &UpdaterConfig) -> Option<PackageReport> {
    let host = Host::host()?;
    places(program)
        .into_iter()
        .find_map(|place| UpdateSource::Directory(place).package(host).ok())
        .map(|path| report(&path, config))
}

/// The folders that can hold the package: the one Setup is in, and the unpacked package
/// that Setup itself is a part of (`installer/` in it).
fn places(program: &Path) -> Vec<PathBuf> {
    // On macOS the program is inside `<name>.app/Contents/MacOS/`.
    let app = program
        .ancestors()
        .find(|path| path.extension() == Some(OsStr::new("app")));
    let Some(folder) = app.unwrap_or(program).parent() else {
        return Vec::new();
    };
    let package = folder
        .parent()
        .filter(|package| package.join(aidex_bundle::MANIFEST_FILE_NAME).is_file());
    [Some(folder), package]
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Bundle, Fixture};
    use std::fs;

    #[test]
    fn a_package_next_to_setup_is_found_wherever_setup_keeps_its_program() {
        let fixture = Fixture::new();
        let folder = fixture.folder("download");
        assert_eq!(find(&folder.join("setup"), &fixture.config()), None);
        fs::write(folder.join("holiday.zip"), "not ours").unwrap();
        assert_eq!(find(&folder.join("setup"), &fixture.config()), None);

        let archive = fixture.archive("download", &Bundle::new("0.2.0"));
        fixture.archive("download", &Bundle::new("0.1.0"));
        for program in ["setup", "AiDEX Setup.app/Contents/MacOS/aidex-installer"] {
            let found = find(&folder.join(program), &fixture.config()).unwrap();
            assert_eq!(Path::new(&found.path), archive);
            assert_eq!(found.error, None);
            let details = found.details.unwrap();
            assert_eq!(details.version, "0.2.0");
            assert_eq!(details.signer, "setup-tests");
            assert_eq!(details.signer_key_id, fixture.key.key_id());
            assert!(details.required_bytes > details.installed_bytes);
        }
    }

    #[test]
    fn setup_finds_the_unpacked_package_it_is_a_part_of() {
        let fixture = Fixture::new();
        let bundle = fixture.bundle("unpacked", &Bundle::new("0.1.0"));
        let program = bundle.join("installer").join("setup");
        let found = find(&program, &fixture.config()).unwrap();
        assert_eq!(Path::new(&found.path), bundle);
        assert_eq!(found.details.unwrap().version, "0.1.0");
        // Without `bundle.json` the folder above says nothing about Setup.
        fs::remove_file(bundle.join("bundle.json")).unwrap();
        assert_eq!(find(&program, &fixture.config()), None);
    }

    #[test]
    fn a_refused_package_says_why_in_plain_words() {
        let fixture = Fixture::new();
        let reason = |path: &Path| {
            let report = report(path, &fixture.config());
            assert_eq!(report.details, None);
            report.error.unwrap()
        };
        let unsigned = fixture.archive("unsigned", &Bundle::new("0.1.0").unsigned());
        assert_eq!(reason(&unsigned).kind, "not_signed");

        let other = if cfg!(windows) {
            Host::LinuxX64
        } else {
            Host::WindowsX64
        };
        let foreign = fixture.bundle("foreign", &Bundle::new("0.1.0").target(other));
        let error = reason(&foreign);
        assert_eq!(error.kind, "incompatible");
        assert!(error.message.contains(computer(other)), "{}", error.message);

        let photos = fixture.folder("photos").join("photos.zip");
        fs::write(&photos, "not an archive").unwrap();
        assert_eq!(reason(&photos).kind, "not_a_package");
        let text = fixture.folder("photos").join("notes.txt");
        fs::write(&text, "hello").unwrap();
        assert_eq!(reason(&text).kind, "not_a_package");
        assert_eq!(reason(&text.with_extension("zip")).kind, "no_package");

        let no_key = UpdaterConfig::new(aidex_bundle::TrustStore::empty());
        let signed = fixture.archive("signed", &Bundle::new("0.1.0"));
        let error = report(&signed, &no_key).error.unwrap();
        assert_eq!(error.kind, "untrusted_key");
        assert!(
            error.message.contains("no release key"),
            "{}",
            error.message
        );
    }
}
