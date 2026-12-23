# Portable distributions

Portable layouts and packaging for AiDEX drives.

- [`layouts/`](layouts/README.md): the drive contract (`aidex-drive.json`, schema v2) and the directories it declares.
- [`packaging/`](packaging/README.md): self-contained CLI bundles, the drive-root launcher, the `bundle.json` and `app/current.json` formats, and the platform support matrix. Bundles are built, installed, and smoke-tested with `aidex-packager`; there are no signed release artifacts yet.
- [`toolchains/`](toolchains/README.md): lock files for third-party programs a bundle can carry, currently Oh My Pi.
- `bootstrap/`, `manifests/`, `model-packs/`: reserved; see each README.

No model payload or third-party program is stored in this repository; the packager downloads what a lock file names and checks its digest.
