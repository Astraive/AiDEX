/**
 * Writes THIRD_PARTY_NOTICES.md: the license texts of the JavaScript, styles and fonts inside the desktop
 * and setup apps. Run `bun run notices` in packages/ui after changing a dependency.
 */
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../../..", import.meta.url));
const OUTPUT = join(ROOT, "THIRD_PARTY_NOTICES.md");
const WORKSPACES = ["apps/desktop", "apps/installer", "packages/client", "packages/ui"];
/** Only their own output reaches an app, not the packages they build with. */
const BUILD_TOOLS = new Set(["next", "tailwindcss", "@tailwindcss/postcss"]);
/** Published without a license text, but from the same repository as a package that has one. */
const SAME_LICENSE: Record<string, string> = { "@ai-sdk/provider-utils": "@ai-sdk/provider" };

type Manifest = { name: string; version: string; license?: string; dependencies?: Record<string, string> };
type Notice = { name: string; version: string; license: string; text: string };

const manifest = (dir: string) => JSON.parse(readFileSync(join(dir, "package.json"), "utf8")) as Manifest;

function locate(from: string, name: string): string {
  for (let dir = from; ; dir = dirname(dir)) {
    const candidate = join(dir, "node_modules", name);
    if (existsSync(join(candidate, "package.json"))) return realpathSync(candidate);
    if (dirname(dir) === dir) throw new Error(`${name} is not installed; run bun install`);
  }
}

const normalized = (path: string) => readFileSync(path, "utf8").replace(/\r\n?/g, "\n").trim();

function licenseText(dir: string): string {
  const files = readdirSync(dir).filter((name) => /^(licen[cs]e|notice|copying)/i.test(name) && !name.endsWith(".spdx"));
  if (files.length > 0) return files.sort().map((name) => normalized(join(dir, name))).join("\n\n");
  // Some packages keep the text in their readme only.
  const readme = join(dir, "README.md");
  return existsSync(readme) ? (/^#+ .*licen[cs]e.*\n+([\s\S]*Copyright[\s\S]*)$/im.exec(normalized(readme))?.[1].trim() ?? "") : "";
}

const found = new Map<string, Notice>();
const pending: string[] = [];

function collect(dir: string): void {
  for (const name of Object.keys(manifest(dir).dependencies ?? {})) {
    // Type packages leave nothing in the built app.
    if (name.startsWith("@aidex/") || name.startsWith("@types/")) continue;
    const location = locate(dir, name);
    const { version, license = "" } = manifest(location);
    const key = `${name}@${version}`;
    if (found.has(key)) continue;
    const text = licenseText(location);
    if (!text) pending.push(key);
    found.set(key, { name, version, license: license.replace(/^apache/, "Apache"), text });
    if (!BUILD_TOOLS.has(name)) collect(location);
  }
}
for (const workspace of WORKSPACES) collect(join(ROOT, workspace));
for (const key of pending) {
  const notice = found.get(key)!;
  const model = [...found.values()].find(({ name }) => name === SAME_LICENSE[notice.name]);
  if (!model) throw new Error(`${key} has no license text. Add it to SAME_LICENSE in scripts/notices.ts.`);
  notice.text = model.text;
}

const copied: Notice[] = [
  { name: "shadcn/ui (component sources)", version: "4.24.1", license: "MIT", text: licenseFrom("components/ui/README.md") },
  { name: "LobeHub icons (brand marks)", version: "1.95.1", license: "MIT", text: quoted("icons/brands/NOTICE.md") },
  { name: "Inter", version: "5.3.2", license: "OFL-1.1", text: read("fonts/inter/LICENSE.txt") },
  { name: "JetBrains Mono", version: "5.3.1", license: "OFL-1.1", text: read("fonts/jetbrains-mono/LICENSE.txt") },
];

function read(path: string): string {
  return normalized(join(ROOT, "packages", "ui", "src", path));
}

function licenseFrom(path: string): string {
  const text = read(path);
  return text.slice(text.lastIndexOf("## License") + "## License".length).trim();
}

function quoted(path: string): string {
  return (read(path).match(/^>.*$/gm) ?? []).map((line) => line.replace(/^> ?/, "")).join("\n").trim();
}

/**
 * Packages under the same text share one copy; each keeps its own copyright lines. The terms can wrap so that
 * a line starts with "copyright holder" or "copyright statement"; those lines belong to the text.
 */
const HOLDER = /^[ \t]*(?:Copyright\b(?! (?:holder|statement|notice|owner))|\(c\) ).*$/gim;
const groups = new Map<string, { text: string; members: { notice: Notice; holders: string[] }[] }>();
const compare = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const notices = [...copied, ...[...found.values()].sort((a, b) => compare(a.name, b.name) || compare(a.version, b.version))];
for (const notice of notices) {
  // Apache-2.0 texts carry copyright wording inside the terms, so they stay whole.
  const holders = notice.license.startsWith("Apache") ? [] : (notice.text.match(HOLDER) ?? []).map((line) => line.trim());
  const text = holders.length ? notice.text.replace(HOLDER, "").replace(/\n{3,}/g, "\n\n").trim() : notice.text;
  const key = text.replace(/[\s"'“”*]+/g, " ").toLowerCase();
  const group = groups.get(key) ?? { text, members: [] };
  group.members.push({ notice, holders });
  groups.set(key, group);
}

const lines = [
  "# Third-party notices",
  "",
  "The desktop and setup apps contain the packages, component sources and fonts below. AiDEX itself is under the MIT license in `LICENSE`. Rust crates are listed separately, in the `licenses/` folder of each release.",
  "",
  "This file is generated by `bun run --cwd packages/ui notices`.",
  "",
  "| Name | Version | License |",
  "| --- | --- | --- |",
  ...notices.map(({ name, version, license }) => `| ${name} | ${version} | ${license} |`),
];
for (const { text, members } of groups.values()) {
  const licenses = [...new Set(members.map(({ notice }) => notice.license))].join(", ");
  lines.push("", `## ${licenses}: ${members[0].notice.name}${members.length > 1 ? ` and ${members.length - 1} more` : ""}`, "");
  for (const { notice, holders } of members) {
    lines.push(`- ${notice.name} ${notice.version}${holders.length ? `: ${[...new Set(holders)].join("; ")}` : ""}`);
  }
  const fence = text.includes("```") ? "~~~" : "```";
  lines.push("", `${fence}text`, text, fence);
}
writeFileSync(OUTPUT, `${lines.join("\n")}\n`);
console.log(`${notices.length} entries, ${groups.size} license texts`);
