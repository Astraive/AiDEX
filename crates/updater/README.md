# aidex-updater

Signed, staged, self-tested AiDEX updates with an atomic pointer switch, crash recovery, and rollback (issue #27). It builds on [`aidex-bundle`](../bundle/README.md), which owns every on-drive format (`bundle.json`, `bundle.sig`, `app/current.json`, `app/update-journal.json`) and the signature and trust-store code the launcher also runs; this crate owns the update *workflow*. User-facing instructions are in [`portable/packaging/README.md`](../../portable/packaging/README.md#updates).

## API

- `Updater::new(DrivePaths, Target, UpdaterConfig)` / `Updater::for_host(paths, config)`, `.with_events(Arc<dyn EventSink>)` (`update.*` events, best effort), `.in_daemon()` (the updater of the daemon that runs on the drive; any other one prunes nothing while there is a daemon).
- `UpdaterConfig { trust: TrustStore, self_test: Arc<dyn SelfTest>, limits: UpdateLimits { max_archive_bytes (2 GiB), extract: ExtractLimits } }`; `UpdaterConfig::builtin()` (compiled-in trust + `ProcessSelfTest`), `new(trust)`, `with_self_test`, `with_limits`. The drive's `manifests/revoked-keys.json` is added to the trust store at every operation.
- `UpdaterConfig::inspect(&UpdateSource, Target, Option<&DrivePaths>) -> PackageInfo { path, candidate, files, installed_bytes, required_free_bytes, desktop }`: who signed a package, for which computer it is, and what it needs, read from its `bundle.json` and `bundle.sig` only; refuses what an install would refuse because of them, and writes nothing, also not to a drive. `PackageInfo::action_over(current)` compares it with the version that is installed. `UpdateSource::package(target)` only finds the package, such as the newest archive in a folder.
- `check(&UpdateSource, &ApplyOptions) -> CheckReport { source, package, checksum, candidate: CandidateInfo, current, previous, action }` — stages and verifies, changes nothing.
- `apply(&UpdateSource, &ApplyOptions) -> ApplyReport { update_id, action, checksum, candidate, from, to, self_test, launchers, pruned, warnings, restart_required }` and `apply_with(.., hook)`. `apply_monitored(.., Monitor { cancel: &CancelToken, progress: &mut dyn FnMut(Progress { phase, bytes_done, bytes_total }), checkpoint })` reports every block it reads or writes and stops at the next one after `CancelToken::cancel()`, which returns `false` once the new version is being activated.
- `jobs::InstallJobs::{builtin, new(UpdaterConfig)}`: the same install in the background, for setup programs. `start(source, drive_root)`, `status(id)`, `wait(id, timeout)`, `cancel(id)`, `history(drive_root)` → `InstallJob { id, drive_root, started_at, state: running | completed | failed | cancelled | interrupted, phase: check | copy | verify | test | activate, bytes_done, bytes_total, damaged, report, error }`; `damaged` says that the installed version was found damaged and is not replaced yet. See [Install jobs](#install-jobs).
- `rollback(&RollbackOptions) -> RollbackReport { update_id, from, to, signature, launchers, warnings, restart_required }` and `rollback_with(.., hook)`.
- `recover() -> RecoveryReport { outcome: Clean | RolledBack | RolledForward | JournalSetAside, update_id, operation, interrupted_state, active, restored_pointer, removed, warnings }`.
- `leftover_bytes() -> u64`: the space that `recover()` would give back now (staged copies, and a version that was created but never selected); reads only. A setup program adds it to the free space before it says that a package does not fit.
- `status() -> UpdateStatus { target, current, previous, integrity, journal: Option<JournalSummary>, pending, versions, running_dir, restart_required }`.
- `integrity_report(&DrivePaths, Target, &TrustStore, VerifyScope, allow_unsigned) -> IntegrityReport { installed, verified, version, dir, manifest_sha256, verified_files, signature, signer_key_id, sbom: SbomStatus { present, valid, summary, error }, previous, pending_update, reason, error }` — exactly the launcher's check plus the SBOM (`aidex doctor`, `aidex update verify`).
- `UpdateSource::{LocalFile(path), Directory(path)}` (`from_path`); `ApplyOptions { allow_downgrade, allow_unsigned }`; `RollbackOptions { allow_unsigned }`; `UpdateAction::{Install, Upgrade, Repair, DowngradeToPrevious, UpToDate}`; `ChecksumStatus::{Verified, Absent, NotApplicable}`.
- `SelfTest` trait, `ProcessSelfTest { timeout }` (60 s per command), `SelfTestFn(closure)`; `Checkpoint` (12 apply / 6 rollback crash points), `Interrupted`, `Hook`.
- `sbom::{Sbom, Metadata, Component, ComponentType, Hash, LicenseChoice, Property, Dependency, SbomSummary}` (CycloneDX 1.5 model and `Sbom::validate`), `SBOM_BUNDLE_PATH = "docs/sbom.cdx.json"`; `sbom_status(bundle_dir, manifest)`.
- `UpdateError` with stable `reason()` (API `data.reason`), `code() -> ServiceErrorCode`, and `is_integrity()` (CLI exit 11): `busy`, `recovery_required`, `recovery_untrusted`, `not_installed`, `no_previous`, `source_not_found`, `invalid_source`, `no_package`, `checksum_mismatch`, `checksum_missing`, `archive_too_large`, `unsafe_archive`, the signature reasons (`unsigned`, `malformed_signature`, `signature_manifest_mismatch`, `unknown_key`, `revoked_key`, `key_not_valid`, `bad_signature`), `tampered`, `missing_critical_file`, `wrong_target`, `downgrade`, `downgrade_not_previous`, `not_newer`, `invalid_version`, `incompatible_drive_schema`, `host_extraction`, `self_test_failed`, `low_space`, `read_only`, `drive_removed`, `no_trusted_key`, `launcher_missing`, `cancelled`, `interrupted`, `io`.

## State machine (spec §43)

```text
Idle ─▶ Staging ─▶ Verified ─▶ SelfTest ─▶ Switching ─▶ Committed
          │           │           │            │
          └───────────┴───────────┴────────────┴──▶ Aborted (refused, failed, or recovered)
```

| State (journal) | What happens | Crash recovery |
| --- | --- | --- |
| `staging` | recorded once the install lock is taken, the package accepted (size, `SHA256SUMS` when present, target, drive schema, host extraction, **signature** of its `bundle.json`: trusted, unrevoked, in-window key), the version rules applied, and the free space checked. The package is extracted with bounded, link-refusing extraction into `app/staging/<upd_id>/`. | roll back: remove staging |
| `verified` | the copy has the same `bundle.json`; everything about it is checked again, the signature before any hashing; every file hashed, nothing unlisted; launcher destinations preflighted. | roll back |
| `self_test` | staged `aidex --version`, `aidexd --version`, `aidex doctor --json` with `AIDEX_DRIVE_ROOT`, a deadline, and bounded output. | roll back |
| `switching` | the version directory is chosen and recorded, the staged bundle is renamed into `app/versions/` (same volume), and `app/current.json` is replaced (temporary file, fsync, rename; the old entry becomes `previous`). | pointer selects the new bundle **and** it verifies → roll forward; it is signed by the recorded key, which this build does not know → leave everything as it is (`recovery_untrusted`); otherwise roll back to `before` and remove the directory this update created |
| `committed` | drive-root launchers placed from the new bundle, `bundle.json`/`bundle.sig`/SBOM copied to `manifests/<version dir>/`, staging removed, then versions other than current and previous (`KEEP_VERSIONS = 2`) of this target pruned. These steps never undo the switch; failures are warnings. | nothing to undo; leftovers removed |

The journal `app/update-journal.json` (format in `aidex_bundle::UpdateJournal`) is written atomically *before* each step, records the whole pointer as it was (`before`), the target bundle (`to`), whether the operation created its version directory, and the signer. The rollback candidate is `previous` inside `app/current.json` (written atomically with the switch), so there is no separate `previous.json` that could disagree with the pointer after a crash.

`recover()` runs in the daemon right after it publishes its endpoint (so it owns the drive) and before it serves requests. It takes the install lock (`busy` while another program installs), then removes a leftover lock record, temporary files of torn writes (`.current.json.*`, `.update-journal.json.*`), `upd_*` staging debris (including a partly written launcher), and the `stage_*` folders of killed installs, then applies the table above. A `current.json` the filesystem tore is rewritten from the journal's `before`; an unreadable journal is set aside as `update-journal.json.corrupt-<ms>`. In every case the pointer selects either the version that was active before or the new, fully verified one. Only a build that does not know the signer of a version that is already active changes nothing: it cannot tell whether that version is whole, so it neither finishes nor removes it, and a program that knows the signer does.

## Version rules

SemVer 2.0 precedence (build metadata ignored). Newer → `upgrade`. Same version and same `bundle.json` while the active bundle verifies → `up_to_date` (no-op); same version while the active bundle is damaged (including a missing, corrupt, or no longer trusted `bundle.sig`) → `repair` (committed under a new directory name; `previous` kept); a different build of an intact active version → `not_newer`. Older → `downgrade`, unless `allow_downgrade` and the package is exactly the recorded previous bundle (version and `bundle.json` digest), which makes it a rollback delivered as a package. Non-SemVer versions are refused (`invalid_version`).

An update applies these rules before it copies anything. A version that is there and whole is only read, so it needs no free space; its progress is all in the `check` phase.

## Install jobs

A job recovers what an interrupted install left, applies the package, and checks that the launcher would start the result. It never accepts an unsigned package or an older version, and a build without a release key installs nothing and leaves the drive as it is, also after an interrupted install, but for the receipt of its job. `cancel` returns `true` until the new version starts to be activated; the job then ends as `cancelled` without an error, whatever else stopped it: also if another program has the drive, or while it still finishes an interrupted install, which is then left for the next job. `error` is `JobError { code, reason, message, detail, required_bytes, available_bytes }`:

| Code | When |
| --- | --- |
| `low_space` | The package and 64 MiB do not fit next to the versions that are there, or the drive filled up meanwhile. |
| `read_only` | The drive, or its folders, cannot be written. |
| `drive_removed` | The drive's manifest is gone or on another device. Nothing is written after that, and the folder where the drive was mounted stays empty, also if the job was cancelled; the next job or start of AiDEX recovers the drive. |
| `busy` | Another install, update, or rollback has the drive. |
| `not_signed` | No `bundle.sig`. |
| `untrusted_key` | Signed by a key that is unknown, revoked, or was not valid when the package was made, or this build has no key at all. Also if such a key signed the version of an interrupted install (`recovery_untrusted`). |
| `damaged` | The signature, manifest, archive, or a file is not what was published. A listed file of a package folder that has another size, is a link, or is no regular file is refused before anything is copied. |
| `incompatible`, `not_newer`, `no_package`, `self_test_failed`, `occupied`, `failed` | As their names say; `reason` is the finer one. |

Receipts of jobs are in `.aidex/runtime/install-jobs/<id>.json`, without paths of the computer. They are only a history: recovery uses the journal. The end of a job removes all but the newest 20 (`KEEP_RECEIPTS`).

## Guarantees

- Nothing is switched until the package passed signature, integrity, version, and self-test checks; every refusal leaves `app/current.json` byte-for-byte unchanged, removes staging, and records `aborted` with the reason. Tests: `crates/updater/tests/refusals.rs`.
- Power loss at any of the 12 apply checkpoints or 6 rollback checkpoints, with torn temporary files, recovers to the old or the new valid version and leaves no lock, staging, temporary files, or stray version directories (`crates/updater/tests/recovery.rs`).
- A job whose program is killed at any of the 12 checkpoints, or whose drive fills up, turns read-only, or is unplugged, leaves the old or the new version whole and no part of one that a next job does not remove (`crates/updater/tests/jobs.rs`, `crates/updater/tests/mounts.rs`). `mounts.rs` uses real file systems: a tmpfs that is filled or unmounted, and an ext4 disk that is forced read-only, at each checkpoint. Without the right to mount it tests nothing, unless `AIDEX_TEST_MOUNTS` is set, which makes that a failure; CI runs it as root on Linux.
- An update, check, rollback, or recovery writes only to the drive it began on. It looks for that drive before every record, pointer, and version, and after every checkpoint; what it stages is created inside a staging folder that only this drive has. If the drive is removed or exchanged at any moment, the folder where it was mounted stays empty, another drive there stays as it is, and the operation ends with `drive_removed` (or as cancelled). `mounts.rs` removes a drive whose root is the mount point itself at each checkpoint and between any two blocks.
- Unsigned packages are refused unless `allow_unsigned` (development), which emits `update.verified { unsigned_allowed: true }` and a warning; an invalid or untrusted signature is never accepted.
- Running processes never swap their own binaries: a switch takes effect on the next launch (`restart_required`). Pruning never removes current, previous, any other target's entries, or the directory the running executable lives in. While a daemon runs on the drive, only its own updater prunes, because the daemon can be running from a version that is neither current nor previous any more; the next update removes what a setup program left.

## Limitations

- Offline/manual packages only (`LocalFile`, `Directory`); no HTTPS feed. A future feed must still verify the signature (never trust TLS alone).
- One update target per `Updater` (the host's in the daemon); bundles for other targets on the same drive are updated from those hosts. The self-test cannot run foreign binaries.
- On a file system without locks, a crash leaves the drive `busy` until the daemon starts on it; only the daemon may take over the record there.
- On Windows an unplugged drive is recognized by its missing manifest only, not by its device.
- Revocation lists are additive and unsigned (removing an entry from a drive is possible for someone who can write the drive; compiled-in revocations cover that). Updates do not yet deliver revocation lists.
- `doctor`/status report the signer of the active bundle; there is no transparency log or provenance attestation (SLSA) yet.
