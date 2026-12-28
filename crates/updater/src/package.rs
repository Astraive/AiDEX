//! Looking at a package without writing anything: what a setup program shows, and what it
//! refuses, before it changes a drive.

use std::path::PathBuf;

use aidex_bundle::{
    BundleManifest, InstallSource, IntegrityProblem, SignaturePolicy, SignatureState, Target,
    TargetPointer, archive::read_head, required_free_bytes, sha256_hex, verify_signature_bytes,
};
use aidex_drive::DrivePaths;
use serde::{Deserialize, Serialize};

use crate::{
    ApplyOptions, CandidateInfo, UpdateAction, UpdateError, UpdateLimits, UpdateSource,
    UpdaterConfig,
    service::{usable_manifest, verify_manifest},
    source::{self, Package},
    version::decide,
};

/// What a package says about itself, signed by a trusted key. Its files were not read:
/// an install checks each of them after copying it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageInfo {
    /// The archive, or the unpacked bundle directory.
    pub path: PathBuf,
    pub candidate: CandidateInfo,
    pub files: usize,
    /// The size of all its files.
    pub installed_bytes: u64,
    /// The free space an install needs, next to the versions that are already there.
    pub required_free_bytes: u64,
    /// It has the desktop app, not only the command line.
    pub desktop: bool,
}

impl UpdaterConfig {
    /// Find the package for `target` in `source` and check who signed it, for which computer
    /// it is, and that this build can install it. `drive` adds its list of revoked keys.
    /// Unsigned packages are refused.
    pub fn inspect(
        &self,
        source: &UpdateSource,
        target: Target,
        drive: Option<&DrivePaths>,
    ) -> Result<PackageInfo, UpdateError> {
        self.require_key()?;
        let mut trust = self.trust.clone();
        if let Some(drive) = drive {
            trust = trust.with_drive_revocations(drive)?;
        }
        let policy = SignaturePolicy::require(trust);
        let package = source::locate(source, target, &self.limits)?;
        let (manifest, manifest_sha256, signature) =
            package.signed_manifest(target, &policy, &self.limits)?;
        Ok(PackageInfo {
            files: manifest.files.len(),
            installed_bytes: manifest.total_bytes(),
            // What the install itself asks for.
            required_free_bytes: required_free_bytes(package.unpacked_bytes),
            desktop: manifest.desktop().is_some(),
            candidate: CandidateInfo::new(&manifest, manifest_sha256, signature),
            path: package.path,
        })
    }

    /// Refuse to look at a package if this build could not trust any.
    pub(crate) fn require_key(&self) -> Result<(), UpdateError> {
        if self.trust.keys().next().is_none() {
            return Err(UpdateError::NoTrustedKey);
        }
        Ok(())
    }
}

impl Package {
    /// The manifest of the package, its digest, and how its signature was accepted. Refuses
    /// a package that is for another computer or drive. Its files are not looked at.
    pub(crate) fn signed_manifest(
        &self,
        target: Target,
        policy: &SignaturePolicy,
        limits: &UpdateLimits,
    ) -> Result<(BundleManifest, String, SignatureState), UpdateError> {
        let archive = match &self.install {
            InstallSource::Directory(dir) => {
                return verify_manifest(dir, target, policy, None).map_err(|error| match error {
                    // The folder, or its manifest, was there when it was located.
                    UpdateError::Tampered {
                        problem: IntegrityProblem::Missing,
                        ..
                    } => UpdateError::SourceNotFound { path: dir.clone() },
                    other => other,
                });
            }
            InstallSource::Archive(archive) => archive,
        };
        let refused = |error| UpdateError::from_package(error, &[]);
        let head = read_head(archive, &limits.extract).map_err(refused)?;
        let manifest = usable_manifest(archive, &head.manifest, target)?;
        let signature = verify_signature_bytes(
            archive,
            head.signature.as_deref(),
            &head.manifest,
            &manifest.created_at,
            policy,
        )
        .map_err(refused)?;
        Ok((manifest, sha256_hex(&head.manifest), signature))
    }
}

impl PackageInfo {
    /// What installing it over `current` does, or why it is refused.
    /// [`UpdateAction::UpToDate`] stands for the same version: only the install finds out
    /// whether the copy that is there has to be repaired.
    pub fn action_over(
        &self,
        current: Option<&TargetPointer>,
    ) -> Result<UpdateAction, UpdateError> {
        let action = decide(
            current,
            &self.candidate.version,
            &self.candidate.manifest_sha256,
            &ApplyOptions::default(),
            &mut || true,
        );
        match action {
            Err(UpdateError::NotNewer { .. }) => Ok(UpdateAction::UpToDate),
            other => other,
        }
    }
}
