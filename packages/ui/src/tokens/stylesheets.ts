/** Reads the package's own stylesheets for the token tests. Not a CSS parser: it relies on how they are written. */
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

export type Block = {
  selector: string;
  body: string;
  /** The `--aidex-*` declarations, in order. */
  declarations: [name: string, value: string][];
};

export function read(path: string): string {
  return readFileSync(path, "utf8").replace(/\r\n?/g, "\n");
}

export function stripComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, "");
}

/** The value `property` ends up with in a rule body, or undefined. */
export function declared(body: string, property: string): string | undefined {
  const matches = [...body.matchAll(new RegExp(`(?:^|[\\s;{])${property}\\s*:\\s*([^;}]+)`, "g"))];
  return matches.at(-1)?.[1].trim().replace(/\s+/g, " ");
}

/** Innermost rule blocks with their custom property declarations (enough for these flat stylesheets). */
export function blocks(css: string): Block[] {
  const result: Block[] = [];
  for (const match of stripComments(css).matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
    const declarations: Block["declarations"] = [];
    for (const decl of match[2].matchAll(/(--aidex-[a-z0-9-]+)\s*:\s*([^;]+);/g)) {
      declarations.push([decl[1], decl[2].trim().replace(/\s+/g, " ")]);
    }
    // A statement such as `@import "…";` may stand before the selector.
    const selector = match[1].slice(match[1].lastIndexOf(";") + 1).trim().replace(/\s+/g, " ");
    result.push({ selector, body: match[2], declarations });
  }
  return result;
}

export function block(css: string, selector: string): Block {
  const found = blocks(css).find((b) => b.selector === selector);
  if (!found) throw new Error(`missing block ${selector}`);
  return found;
}

/** The declarations of every block that applies to `selector` by itself or in a list, in order. */
export function declarationsOf(css: string, selector: string): Block["declarations"] {
  const found = blocks(css).filter((b) => b.selector.split(/,\s*/).includes(selector));
  if (found.length === 0) throw new Error(`missing block ${selector}`);
  return found.flatMap((b) => b.declarations);
}

/** The declarations of a built-in theme: `:root` of tokens.css, and what the light theme changes. */
export function themeDeclarations(src: string, theme: "dark" | "light"): Map<string, string> {
  const root = declarationsOf(read(join(src, "tokens", "tokens.css")), ":root");
  const light = theme === "light" ? declarationsOf(read(join(src, "styles.css")), 'html[data-theme="light"]') : [];
  return new Map([...root, ...light]);
}

/** Every `.css`, `.ts` and `.tsx` file under `dir`. */
export function sourceFiles(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name !== "node_modules") files.push(...sourceFiles(path));
    } else if (/\.(css|tsx?)$/.test(entry.name)) {
      files.push(path);
    }
  }
  return files;
}
