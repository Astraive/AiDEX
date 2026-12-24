import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

/** Next writes these with a <style> tag of its own. The app window opens index.html only. */
const NOT_FOUND_PAGES = new Set(["404.html", "_not-found.html"]);

/** What in an exported app folder would break in the Tauri window or offline. Empty when all is well. */
export function exportProblems(out: string): string[] {
  if (!existsSync(join(out, "index.html"))) return [`${out} has no index.html`];
  const problems: string[] = [];
  const files = (readdirSync(out, { recursive: true }) as string[]).map((name) => name.replace(/\\/g, "/")).sort();
  for (const name of files) {
    if (name.endsWith(".wasm")) problems.push(`${name}: the content security policy blocks WebAssembly`);
    if (!/\.(html|css|js)$/.test(name)) continue;
    const text = readFileSync(join(out, name), "utf8");
    // Tauri adds a nonce to every <style> in a page, and a nonce turns off 'unsafe-inline', which the
    // components' style attributes need.
    if (name.endsWith(".html") && !NOT_FOUND_PAGES.has(name) && /<style[\s>]/i.test(text)) problems.push(`${name}: contains a <style> tag`);
    if (name.endsWith(".js") && /\bWebAssembly\.(?:instantiate|compile|Module|Instance)/.test(text)) {
      problems.push(`${name}: uses WebAssembly, which the content security policy blocks`);
    }
    if (name.endsWith(".css")) {
      if (/@import\s+(?:url\()?["']?(?:https?:)?\/\//i.test(text) || /url\(["']?(?:https?:)?\/\//i.test(text)) {
        problems.push(`${name}: loads something from the network`);
      }
      // `font-src` falls back to 'self', so an inlined font would not load.
      if (/url\(["']?data:(?:font|application\/(?:x-)?font)/i.test(text)) problems.push(`${name}: contains an inlined font`);
    }
  }
  if (!files.some((name) => name.endsWith(".woff2"))) problems.push("no bundled font");
  if (!files.includes("THIRD_PARTY_NOTICES.md")) problems.push("no THIRD_PARTY_NOTICES.md");
  return problems;
}
