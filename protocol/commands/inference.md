# `inference.*`

Models that run on this computer, imported to the drive and served by the
bundled inference runtime.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `inference.catalog` | none | `{models: [ManagedModel...], runtime: InferenceRuntime\|null, settings: StartOptions\|null}`; `settings` are those of the last successful start |
| `inference.import` | `{source, name?}` (absolute path of a GGUF file; `name` 1-128 bytes, default the file name) | `ManagedModel`; the file is copied to the drive and checked against `<source>.sha256` when that exists |
| `inference.model.remove` | `{id}` | `{removed: true}`; the loaded model is `conflict` |
| `inference.runtime.install` | `{source?}` (folder with the runtime's manifest; default the bundled component) | `InferenceRuntime`; every file is verified against the manifest, and an installed runtime is never replaced (`conflict`) |
| `inference.start` | `StartOptions` | `InferenceStatus` once the model answers; `conflict` while a model is loaded or starting |
| `inference.stop` | none | `InferenceStatus`; also cancels an operation in progress |
| `inference.status` | none | `InferenceStatus` |
| `inference.cancel` | none | `{cancelled: true}`; cancels an import, installation or start in progress, if any |
| `inference.host` | `{probe_gpu?: bool}` (default `false`) | `{resources: {total_ram_bytes, available_ram_bytes, physical_cores, logical_cores, cpu_brand}, gpu: GpuStatus}`; the probe may run `nvidia-smi`, and later starts plan with its result |

`ManagedModel` is `{id, name, path, sha256, size_bytes, gguf_version, context_window: number|null, availability: "available"|"missing"|"corrupt"}`. `InferenceRuntime` is `{release, platform, path, executable, verified, gpu_supported}`. `StartOptions` is `{model_id, backend?: "auto"|"cpu"|"gpu", context_window?, threads?}`; `gpu` is `unavailable`, because no GPU backend can be proven to work.

`InferenceStatus` is `{state: "stopped"|"starting"|"ready"|"failed", model_id, model_name, startup_error, backend, endpoint, pid, context_window, threads, plan, controls, limitations}`: `context_window` and `threads` are what the start asked for, and `plan` holds the values chosen for this computer with their `reasons`. Fields that do not apply are `null`. `GpuStatus` is `{state: "not_probed"}`, `{state: "detected", source, devices: [{vendor, name, vram_bytes, driver_version, unified_memory}]}`, `{state: "not_detected", source}`, or `{state: "unknown", reason}`.
