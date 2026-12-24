//! Portable-drive path validation, the schema-v2 manifest with explicit v1 migration,
//! safe drive operations, service directory resolution, and read-only volume discovery.
//!
//! The root-level `aidex-drive.json` file is the sole drive manifest. Initialization
//! creates only manifest-declared directories and migrates a valid schema-v1 manifest
//! only through an explicit, backed-up, verified transform; status and [`DrivePaths`]
//! never repair or rewrite missing, malformed, or unsupported manifest state. Relative
//! paths are validated before filesystem use.

mod error;
mod layout;
mod manifest;
mod migration;
mod ops;
mod path;
mod paths;
mod platform;
mod staged;
mod volume;

pub use error::DriveError;
pub use layout::{DriveLayout, DriveLayoutV1};
pub use manifest::{
    CURRENT_SCHEMA_VERSION, DriveManifest, DriveManifestV1, MANIFEST_FILE_NAME, ManifestError,
    StoredManifest, V1_SCHEMA_VERSION,
};
pub use migration::V1_BACKUP_FILE_NAME;
pub use ops::{
    DriveStatus, InitOptions, StatusOptions, init, init_with, resolve_root, status, status_with,
    writable_probe,
};
pub use path::{PathError, RelativePath};
pub use paths::{DrivePaths, create_private_dir, platform_runtime_name};
pub use platform::{available_bytes, is_windows_drive_root, occupied_bytes};
pub use volume::{RemovableStatus, VolumeInfo, has_manifest, list_volumes, volume_for};
