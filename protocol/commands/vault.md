# `vault.*`

The encrypted vault: its state, passphrase and stored secrets.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `vault.status` | none | `{state: "missing"\|"locked"\|"unlocked"\|"unavailable", vault_id?, secrets?, has_recovery_key?, unlocked_by?, unlocked_at?, idle_lock_secs?, reason?, message?}` |
| `vault.init` | `{passphrase, recovery?: bool}` | `{state: "unlocked", vault_id, recovery_key?}`; the recovery key is returned only here, once |
| `vault.unlock` | `{passphrase}` or `{recovery_key}` | `vault.status` result |
| `vault.lock` | none | `{state, was_unlocked, revoked_handles}`; active runs are cancelled first, while the record key is still available, so they are recorded as `cancelled` (native runs, and external runs whose vendor process is working), and the lock cleanup (uploads in flight aborted, official runtime logins cancelled, vendor processes ended, every launch parked for an approval released with its temporary home, `vault.locked` recorded) has run when it returns. A run on an external runtime waiting for an approval is not cancelled: as after the idle auto-lock, the next unlock settles it as `interrupted` (its approval `expired`) and `run.resume` continues it from its saved reference. A child run waiting so whose parent is still active (an external parent whose vendor turn is running) is the exception: it is cancelled with that parent |
| `vault.secret.set` | `{name, value, consumers?: ["provider:<id>"\|"mcp:<id>"\|"process:<id>"\|"git:<host>"], kind?}` | `SecretMeta {secret_ref, name, kind, created_at, updated_at, policy: {allowed_consumers}}` (never the value); a managed record is refused (see below) |
| `vault.secret.list` | none | `{secrets: [SecretMeta...], managed: [name...]}`: secrets sorted by name; `managed` (always present) names the listed records AiDEX owns |
| `vault.secret.delete` | `{name}` | `{deleted: SecretMeta}`; a managed record is refused (see below) |
| `vault.passphrase.change` | `{old_passphrase?, new_passphrase}` (`old_passphrase` may be omitted only after a recovery-key unlock) | `{changed: true}` |

## Errors, lock cleanup and managed records

Vault errors carry `data.reason`, the stable `aidex_vault::VaultErrorKind` name (e.g. `vault_not_found`, `vault_exists`, `locked`, `wrong_passphrase`, `corrupt`, `tampered`, `missing_header`, `unsupported_version`, `forbidden_consumer`, `secret_not_found`, `conflict`). Wrong credentials and a locked vault use `vault_locked`; other vault errors use their `ServiceErrorCode` mapping. An error that ended the unlocked session (`conflict`: `vault.json` changed behind the daemon, or `io` from an uncertain commit of the vault's own header) also carries `data.session_dropped: true`: the vault is now locked and must be unlocked again (this applies to `vault.secret.*`, `vault.passphrase.change`, `settings.*`, `model.preferences.*`, and `appearance.*`).

Every end of an unlocked session (`vault.lock`, `emergency.stop` with `lock_vault`, the idle auto-lock, or a dropped session) cancels native runs, aborts attachment uploads in flight, cancels pending official runtime logins, ends vendor processes, releases every launch an external runtime parked for an approval (its temporary home is removed), stops MCP servers, and records `vault.locked` once, before the next unlock completes. `vault.init` and `vault.unlock` then settle runs such an end left without a final state (cancelled while the record key was gone, or waiting on an approval whose prepared plan the lock dropped): they become `interrupted` and their pending approvals `expired`; nothing is continued. This is best effort and never fails the unlock.

Records AiDEX itself owns are managed: the native record key (`native-record-encryption-key`), the runtime state key (`external-runtime-encryption-key`), the app, model and appearance preferences (`aidex-preferences`, `aidex-model-preferences`, `aidex-appearance`), and account sign-ins (`oauth.*`). `vault.secret.list` names the stored ones in `managed`, and `vault.secret.set` and `vault.secret.delete` refuse them with `policy_denied` and `data.reason = "managed_secret"` before the vault is touched (deleting the native record key would make every native conversation undecryptable). The one exception: `vault.unlock` while the vault is unlocked but `vault.json` changed on disk replaces the session without any of this, because the vault never locks.

Parameters of `vault.*` methods may contain passphrases or secret values: they are only accepted over this authenticated local connection and are never echoed in error messages (invalid-parameter errors name at most a missing field). Secret handles are issued and resolved inside the daemon for the broker; no IPC method returns a secret value.

## Events

Workspace and vault methods record their events in the drive log after the change commits: `workspace.added` (add, create_drive), `workspace.selected`, `workspace.removed`, `workspace.ephemeral_created|ephemeral_applied|ephemeral_discarded` (each scoped to the workspace named in the event), and drive-wide `vault.unlocked` (init, unlock). If that append fails the change is not undone and the method returns `internal_error` with `data: {reason: "event_not_recorded", committed: true}`. `vault.init` is the exception: it returns its result anyway, because that is the only copy of the recovery key (the daemon's error output notes the missing event). A `vault.unlock` that returns this error has still unlocked the vault. `vault.locked` is recorded once for every end of an unlocked session (`vault.lock`, `emergency.stop` with `lock_vault`, the idle auto-lock, or a dropped session), best effort: the session has already ended, so a failed append is not reported. An unlock that replaces a session whose `vault.json` changed on disk records only `vault.unlocked`: the vault never locked.
