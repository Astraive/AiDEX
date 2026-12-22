import type { NextConfig } from "next";

const isProduction = process.env.NODE_ENV === "production";
const devHost = process.env.TAURI_DEV_HOST ?? "localhost";
// `next dev --port` sets PORT, so several checkouts can run side by side.
const devPort = process.env.PORT ?? "3311";

const config: NextConfig = {
  output: "export",
  images: { unoptimized: true },
  // Stops `next dev` from adding its upgrade instructions to AGENTS.md.
  experimental: { agentUpgrade: false },
  assetPrefix: isProduction ? undefined : `http://${devHost}:${devPort}`,
  transpilePackages: ["@aidex/client", "@aidex/ui"],
  turbopack: {
    // The diff library brings a WebAssembly engine it never starts, and the app window blocks WebAssembly.
    resolveAlias: {
      "@shikijs/engine-oniguruma": "@aidex/ui/no-webassembly",
      "@shikijs/engine-oniguruma/wasm-inlined": "@aidex/ui/no-webassembly",
    },
  },
};

export default config;
