# `update.*`

Updates of the AiDEX bundle on the drive.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `update.status` | none | `{target, current, previous, integrity: IntegrityReport, journal, pending, versions, running_dir, restart_required, daemon_version, recovery, recovery_error}` |
| `update.check` | `{source, allow_downgrade?, allow_unsigned?}` (`source` absolute: archive, unpacked bundle, or release folder) | `{source, package, checksum: verified\|absent\|not_applicable, candidate: {version, target, manifest_sha256, created_at, git_commit, signature, sbom}, current, previous, action: install\|upgrade\|repair\|downgrade_to_previous\|up_to_date}` (nothing changes) |
| `update.apply` | `{source, allow_downgrade?, allow_unsigned?}` | `{update_id, action, checksum, candidate, from, to, self_test, launchers, pruned, warnings, restart_required}` |
| `update.rollback` | `{allow_unsigned?}` or none | `{update_id, from, to, signature, launchers, warnings, restart_required}` |

Update errors carry `data.reason` (stable: `unsigned`, `malformed_signature`, `signature_manifest_mismatch`, `unknown_key`, `revoked_key`, `key_not_valid`, `bad_signature`, `tampered`, `missing_critical_file`, `unsafe_archive`, `checksum_mismatch`, `checksum_missing`, `archive_too_large`, `wrong_target`, `downgrade`, `downgrade_not_previous`, `not_newer`, `invalid_version`, `incompatible_drive_schema`, `host_extraction`, `self_test_failed`, `busy`, `recovery_required`, `recovery_untrusted`, `not_installed`, `no_previous`, `source_not_found`, `no_package`, `low_space`, `read_only`, `drive_removed`, `no_trusted_key`, ...) and `data.integrity` (`true` for authenticity and integrity refusals, which are `conflict`; version and platform refusals are `incompatible_version`).

The switch takes effect on the next launch: the daemon never replaces its running binaries (`restart_required`). Interrupted updates are recovered when the daemon starts, before it serves; `update.status.recovery` reports what happened. Updates record `update.staged`, `update.verified`, `update.switched`, `update.rolled_back`, and `update.failed`.
