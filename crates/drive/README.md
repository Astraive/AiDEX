# aidex-drive

Owns the portable drive contract: the root-level `aidex-drive.json` manifest (schema v2, with an explicit migration from v1), safe `init`/`status` operations, and `DrivePaths`, the single resolver services use to find their drive directories. The layout, directory meanings, and migration procedure are specified in [`portable/layouts/README.md`](../../portable/layouts/README.md).

## API

- `init(root)` validates a removable drive root, migrates a valid v1 manifest, writes a missing manifest, and creates every declared directory. A drive without a current manifest needs 10 MiB of free space. `init_with(root, InitOptions { require_removable: false })` does the same for tests, explicitly chosen developer folders, and the installer's per-user folder; AiDEX never skips the removable check implicitly. Both ask for the same free space.
- `status(root)` reports root, writability, free space, and schema version without changing anything; `status_with(root, StatusOptions { require_removable: false })` does the same for an explicitly chosen developer folder or a per-user install (frontends use it to report health without treating the folder as removable media). A v1 drive succeeds; `DriveStatus::migration_required()` and `migration_advice()` say that `aidex init --drive <root>` migrates it.
- `DrivePaths::open(root)` reads a schema-v2 manifest without mutation and returns `DriveError::MigrationRequired` for v1. It does not apply the removable check. `DrivePaths::from_layout(root, layout)` builds paths without I/O. There is one accessor per layout entry (`runtime()`, `models()`, `agents()`, `skills()`, `mcp()`, `plugins()`, `policies()`, `workspaces()`, `cache()`, `tmp()`, `logs()`, `app()`, `manifests()`, `vault()`, `identity()`, `sessions()`, `config()`, `memory()`, `index()`), plus `runtime_state()` (`.aidex/runtime`) and `platform_runtime()` (`runtime/<os>-<arch>`, or `None` on unnamed platforms).
- `DrivePaths::ensure_dir(dir)` creates a directory only when it is a declared directory, `.aidex/runtime`, or beneath one of them.
- `available_bytes(path)` is the space this user can still write on the volume of an existing path, asked from the file system (`df` or `Get-Volume` only when it does not answer).
- `occupied_bytes(path)` is the space a file or folder takes up there, in whole clusters: what deleting it gives back.
- `writable_probe(folder)` says whether files can be created in an existing folder, by creating one and deleting it; a full volume is `LowSpace`, any other refusal `ReadOnly`. The installer asks before it offers to install.
- `create_private_dir(path)` creates one directory that only its owner can enter (mode 0700 on Unix). The installer uses it for the per-user target.
- `list_volumes()` lists mounted volumes as `VolumeInfo { root, label, filesystem, total_bytes, free_bytes, removable: RemovableStatus, system, has_aidex_manifest, schema_version }`; `volume_for(path)` returns the volume holding a path. `RemovableStatus` is `Removable` (removable media), `UsbFixed` (a fixed disk on the USB bus, such as a portable SSD), `Fixed` (also every volume on the disk the computer runs from, even when that is eMMC storage or a USB disk), or `Unknown`; `VolumeInfo::is_eligible()` is true for the first two when the volume is not the system volume. The removable check in `init`/`status` uses the same classification. Discovery is read-only: Windows runs one PowerShell query (`Get-Volume` joined with the bus type and system flags of `Get-Partition | Get-Disk`; a filter letter is passed through an environment variable), Linux reads `/proc/mounts`, sysfs (`removable`, a `/usb` device path, `slaves`), `/dev/disk/by-label`, and `df -Pk` over the listed mounts, and macOS reads `df -Pkl` and `diskutil info`.
- `has_manifest(root)` says whether something named `aidex-drive.json` is at a root, usable or not (`VolumeInfo::has_aidex_manifest` for a volume).
- `StoredManifest::from_json` decodes v1 or v2; `DriveManifest::from_json` accepts only the current schema. `DriveError::code()` maps every error to a stable `aidex_core::ServiceErrorCode`.

## Guarantees

- Manifests are closed schemas. Malformed, unknown-version, and invalid manifests are reported and never rewritten.
- `init` stages a new manifest in `aidex-drive.json.init-tmp` and renames it into place after an fsync, so an interrupted `init` can be retried. (Builds without this step could leave an empty or truncated `aidex-drive.json`; it is reported as malformed, and must be deleted by hand.)
- Layout paths are relative, traversal-free, and unique (compared case-insensitively). Reserved metadata names cannot be claimed.
- v1 → v2 migration keeps the original bytes in `aidex-drive.v1.json`, installs the new manifest by fsync and atomic rename, verifies it, and can be retried after an interruption at any step. A conflicting backup aborts with no changes.
- Writes that a full drive or a used-up quota stops are `LowSpace`, and those on a read-only file system are `ReadOnly`; other write errors are `Io`.
- Directory creation (in `init` and `ensure_dir`) refuses existing symbolic links, Windows junctions, and non-directories below the root.
- On Unix, `init` and `ensure_dir` create every `private_*` directory (with its parents) and `.aidex/runtime` with mode 0700. A directory that already exists keeps its mode, and file systems without permissions (FAT, exFAT) ignore it.

## Limitations

- Accessors are lexical. `ensure_dir` expects absolute paths spelled under `DrivePaths::root()` (on Windows that root is canonical, with a `\\?\` prefix), so derive paths from the accessors.
- The root itself is trusted after canonicalization; only components below it are checked for links. Checks are not atomic with later file opens, so a process that can rewrite the drive concurrently could still swap a directory for a link.
- Removable-media detection is heuristic: Windows drive type plus disk bus type, Linux sysfs `removable` plus a USB device path, macOS `diskutil` removable media plus protocol. USB-attached fixed disks are accepted (portable SSDs report themselves as fixed); internal SATA/NVMe disks, unclassified volumes, and the system volume are refused. Thunderbolt enclosures are classified as fixed. On macOS the disk that holds `/` is recognized by its APFS container, so another container on the same USB disk still counts as that USB disk. Linux and macOS volume listing are best effort and only parser-tested on CI. Windows queries shell out to PowerShell.
- Durability of rename and directory fsync on exFAT/FAT32 is best effort and has not been verified on real removable media.
- Nothing here encrypts data; beyond the owner-only mode on Unix, `private/` directories rely on the owning services for protection.
