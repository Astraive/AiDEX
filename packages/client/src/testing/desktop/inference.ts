import type { InferenceCatalog, InferenceStatus } from "../../dto/inference";
import type { InferenceMethods } from "../../methods/inference";
import type { Handlers } from "../handlers";
import type { DesktopState } from "./state";

const catalog: InferenceCatalog = {
  models: [
    {
      id: "qwen-coder-7b",
      name: "Qwen Coder 7B Q4",
      path: "models/qwen-coder-7b-q4.gguf",
      sha256: "cd".repeat(32),
      size_bytes: 4_680_000_000,
      gguf_version: 3,
      context_window: 32_768,
      availability: "available",
    },
  ],
  runtime: {
    release: "b6123",
    platform: "windows-x64",
    path: "runtime/llama.cpp",
    executable: "llama-server.exe",
    verified: true,
    gpu_supported: true,
  },
  settings: null,
};

const stopped: InferenceStatus = {
  state: "stopped",
  model_id: null,
  model_name: null,
  startup_error: null,
  backend: null,
  endpoint: null,
  pid: null,
  context_window: null,
  threads: null,
  limitations: ["GPU availability is not proven; auto uses CPU"],
};

export function inferenceHandlers({ empty }: DesktopState): Handlers<InferenceMethods> {
  return {
    "inference.catalog": () => (empty ? { models: [], runtime: null, settings: null } : catalog),
    "inference.status": () => stopped,
  };
}
