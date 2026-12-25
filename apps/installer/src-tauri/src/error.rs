//! `SetupError`: the error shape every setup command returns to the UI. It matches the
//! desktop's `BridgeError` (`code`, `kind`, `message`, `data`) so `@aidex/client` decodes both.

use aidex_core::ServiceErrorCode;
use aidex_drive::DriveError;
use aidex_updater::{
    jobs::{JobError, JobErrorCode},
    UpdateError,
};
use serde::Serialize;
use std::{
    fmt,
    io::{self, ErrorKind},
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SetupError {
    /// Stable cross-service category (`aidex_core::ServiceErrorCode`, snake_case).
    pub code: &'static str,
    /// Finer stable identifier: that of an install job (`JobErrorCode`) where one fits,
    /// or `not_eligible`, `corrupt_manifest`, `not_a_package`, ...
    pub kind: &'static str,
    /// A sentence for the person at the computer.
    pub message: String,
    pub data: ErrorData,
}

/// More about an error, in the fields that the error of an install job has as well.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ErrorData {
    /// What exactly went wrong, for a report.
    pub detail: Option<String>,
    pub required_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

impl SetupError {
    pub fn new(code: ServiceErrorCode, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: service_code_name(code),
            kind,
            message: message.into(),
            data: ErrorData::default(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::Internal, "internal", message)
    }

    pub fn drive_removed(detail: impl Into<String>) -> Self {
        Self::job(JobErrorCode::DriveRemoved).detailed(detail)
    }

    /// The drive has `available` bytes, but `required` are needed.
    pub fn low_space(required: u64, available: u64) -> Self {
        let mut error = Self::job(JobErrorCode::LowSpace);
        error.data.required_bytes = Some(required);
        error.data.available_bytes = Some(available);
        error
    }

    /// `error` of the system about `path`: a full or read-only drive by its own kind,
    /// anything else with `message`.
    pub fn writing(message: impl Into<String>, path: &Path, error: &io::Error) -> Self {
        let known = match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::job(JobErrorCode::LowSpace),
            ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => {
                Self::job(JobErrorCode::ReadOnly)
            }
            _ => Self::new(ServiceErrorCode::Internal, "io", message),
        };
        known.detailed(format!("{}: {error}", path.display()))
    }

    /// The kind and the sentence of a failed install job.
    pub fn job(code: JobErrorCode) -> Self {
        let (service, kind) = match code {
            JobErrorCode::LowSpace => (ServiceErrorCode::Unavailable, "low_space"),
            JobErrorCode::ReadOnly => (ServiceErrorCode::PermissionDenied, "read_only"),
            JobErrorCode::DriveRemoved => (ServiceErrorCode::Unavailable, "drive_removed"),
            JobErrorCode::Busy => (ServiceErrorCode::Conflict, "busy"),
            JobErrorCode::NotSigned => (ServiceErrorCode::Conflict, "not_signed"),
            JobErrorCode::UntrustedKey => (ServiceErrorCode::Conflict, "untrusted_key"),
            JobErrorCode::Damaged => (ServiceErrorCode::Conflict, "damaged"),
            JobErrorCode::Incompatible => (ServiceErrorCode::IncompatibleVersion, "incompatible"),
            JobErrorCode::NotNewer => (ServiceErrorCode::IncompatibleVersion, "not_newer"),
            JobErrorCode::NoPackage => (ServiceErrorCode::NotFound, "no_package"),
            JobErrorCode::SelfTestFailed => (ServiceErrorCode::Conflict, "self_test_failed"),
            JobErrorCode::Occupied => (ServiceErrorCode::Conflict, "occupied"),
            JobErrorCode::Failed => (ServiceErrorCode::Internal, "failed"),
        };
        Self::new(service, kind, code.message())
    }

    pub fn detailed(mut self, detail: impl Into<String>) -> Self {
        self.data.detail = Some(detail.into());
        self
    }
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.kind, self.code, self.message)
    }
}

impl std::error::Error for SetupError {}

impl From<JobError> for SetupError {
    fn from(error: JobError) -> Self {
        Self {
            message: error.message,
            data: ErrorData {
                detail: error.detail,
                required_bytes: error.required_bytes,
                available_bytes: error.available_bytes,
            },
            ..Self::job(error.code)
        }
    }
}

impl From<UpdateError> for SetupError {
    fn from(error: UpdateError) -> Self {
        JobError::from(&error).into()
    }
}

impl From<DriveError> for SetupError {
    fn from(error: DriveError) -> Self {
        let code = error.code();
        let detail = error.to_string();
        let kind = match error {
            DriveError::ReadOnly(_) => return Self::job(JobErrorCode::ReadOnly).detailed(detail),
            DriveError::LowSpace {
                available,
                required,
            } => return Self::low_space(required, available).detailed(detail),
            DriveError::CorruptManifest(..) => {
                return Self::new(
                    code,
                    "corrupt_manifest",
                    "The file aidex-drive.json is damaged or from a newer version of AiDEX. Setup does not change it.",
                )
                .detailed(detail)
            }
            DriveError::InvalidRoot(_) => "invalid_root",
            DriveError::NotRemovable(_) => "not_removable",
            DriveError::MissingManifest(_) => "missing_manifest",
            DriveError::Io(_) => "drive_io",
            DriveError::Discovery(_) => "discovery",
            DriveError::MigrationRequired(_) => "migration_required",
            DriveError::MigrationConflict(_) => "migration_conflict",
            DriveError::MigrationFailed(_) => "migration_failed",
            DriveError::UnmanagedPath(_) => "unmanaged_path",
            DriveError::UnsafeComponent(_) => "unsafe_component",
        };
        Self::new(code, kind, detail)
    }
}

/// The snake_case wire name of a service category.
fn service_code_name(code: ServiceErrorCode) -> &'static str {
    match code {
        ServiceErrorCode::InvalidArgument => "invalid_argument",
        ServiceErrorCode::NotFound => "not_found",
        ServiceErrorCode::PermissionDenied => "permission_denied",
        ServiceErrorCode::Conflict => "conflict",
        ServiceErrorCode::IncompatibleVersion => "incompatible_version",
        ServiceErrorCode::Unavailable => "unavailable",
        ServiceErrorCode::Internal => "internal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_errors_keep_their_service_code_and_a_stable_kind() {
        let value = serde_json::to_value(SetupError::from(DriveError::NotRemovable("C:\\".into())))
            .unwrap();
        assert_eq!(value["code"], "invalid_argument");
        assert_eq!(value["kind"], "not_removable");
        assert!(value["message"].as_str().unwrap().contains("removable"));
        assert_eq!(value["data"]["detail"], serde_json::Value::Null);
    }

    #[test]
    fn a_full_or_read_only_drive_reads_the_same_wherever_it_is_noticed() {
        let space = JobErrorCode::LowSpace.message();
        let from_drive = SetupError::from(DriveError::LowSpace {
            available: 1,
            required: 2,
        });
        let from_job = SetupError::from(UpdateError::LowSpace {
            available: 1,
            required: 2,
        });
        for error in [&from_drive, &from_job] {
            assert_eq!((error.code, error.kind), ("unavailable", "low_space"));
            assert_eq!(error.message, space);
            assert_eq!(error.data.required_bytes, Some(2));
            assert_eq!(error.data.available_bytes, Some(1));
        }
        let path = Path::new("AiDEX");
        let denied = SetupError::writing("no", path, &ErrorKind::PermissionDenied.into());
        let read_only = SetupError::from(DriveError::ReadOnly("H:\\".into()));
        for error in [&denied, &read_only] {
            assert_eq!((error.code, error.kind), ("permission_denied", "read_only"));
            assert_eq!(error.message, JobErrorCode::ReadOnly.message());
        }
        let other = SetupError::writing("Cannot do it.", path, &ErrorKind::NotFound.into());
        assert_eq!((other.kind, &*other.message), ("io", "Cannot do it."));
        assert!(other.data.detail.unwrap().starts_with("AiDEX: "));
    }

    #[test]
    fn every_job_error_has_the_name_that_jobs_report() {
        for code in [
            JobErrorCode::LowSpace,
            JobErrorCode::ReadOnly,
            JobErrorCode::DriveRemoved,
            JobErrorCode::Busy,
            JobErrorCode::NotSigned,
            JobErrorCode::UntrustedKey,
            JobErrorCode::Damaged,
            JobErrorCode::Incompatible,
            JobErrorCode::NotNewer,
            JobErrorCode::NoPackage,
            JobErrorCode::SelfTestFailed,
            JobErrorCode::Occupied,
            JobErrorCode::Failed,
        ] {
            assert_eq!(
                serde_json::to_value(code).unwrap(),
                SetupError::job(code).kind
            );
        }
    }
}
