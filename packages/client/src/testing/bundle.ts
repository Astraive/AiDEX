import { execFileSync } from "node:child_process";
import path from "node:path";
import type { App } from "./serving";

/** The mock host of `app` as one script for `addInitScript`, built from its source. */
export function bundleMock(app: App): string {
  const entry = path.join(__dirname, app, "browser.ts");
  return execFileSync("bun", ["build", entry, "--target=browser", "--format=iife"], {
    encoding: "utf8",
  });
}
