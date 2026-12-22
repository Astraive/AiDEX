import { execFileSync } from "node:child_process";
import path from "node:path";
import { test as setup } from "@playwright/test";

setup("build the static export", () => {
  setup.setTimeout(10 * 60_000);
  execFileSync("bun", ["run", "build"], {
    cwd: path.dirname(__dirname),
    // Playwright sets NODE_ENV to `test`.
    env: { ...process.env, NODE_ENV: "production" },
    stdio: "inherit",
  });
});
