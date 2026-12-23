/**
 * Last step of an app's build: puts the third-party notices into the exported folder, then checks that the
 * export runs under the Tauri content security policy and without a network.
 *
 * Usage: bun ../../packages/ui/scripts/finish-export.ts <export folder>
 */
import { copyFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { exportProblems } from "./exportProblems";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Give the export folder, e.g. out");
const out = resolve(folder);
copyFileSync(fileURLToPath(new URL("../../../THIRD_PARTY_NOTICES.md", import.meta.url)), join(out, "THIRD_PARTY_NOTICES.md"));

const problems = exportProblems(out);
if (problems.length > 0) {
  console.error(problems.map((problem) => `- ${problem}`).join("\n"));
  process.exit(1);
}
