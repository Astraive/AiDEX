# Onboarding feature

The first run is one path: drive, passphrase, Oh My Pi, model, project, first thread (`steps.ts`). The first two are the launch screens (`../launch`). `FirstRunGate`, around the workspace, shows the rest while the drive has no thread. A link followed from the guide shows the workspace until the start screen is opened again.

Whether a step is done is always read from the drive, so a reload resumes at the right step. What the user chose to leave for later is kept for the window only (`progress.ts`).
