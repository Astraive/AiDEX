# Launch feature

Owns the screens shown before the workspace. `../../app/App.tsx` steps through them in order, passing any that needs nothing:

1. `SelectDrivePage` — only when no drive resolved (AiDEX was not started from its drive and `AIDEX_DRIVE_ROOT` is unset or unusable). The chosen folder goes to `select_drive` and is kept for this session only; "Continue without a drive" opens the workspace, where screens say that live data needs a drive.
2. `UnlockPage` — the live drive (volume label, root, kind, size, where it came from), AiDEX Core status with Start, and the drive's vault from `vault.status`. Its heading follows the step. `missing` shows `VaultSetupForm` (`vault.init`, passphrase of at least 8 characters, optional recovery key shown once and confirmed before going on; `recovery.ts` notes an unconfirmed one so a reload says so), `locked` shows `UnlockForm` (`vault.unlock` with the passphrase or recovery key), `unlocked` goes on by itself, and `unavailable` explains why nothing changed. Secrets go straight to the daemon and are cleared from state on submit. Going on without unlocking is always possible.

The workspace then guides a drive without threads to its first one (`../onboarding`).
