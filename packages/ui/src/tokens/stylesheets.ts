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
    result.push({ selector: match[1].trim().replace(/\s+/g, " "), body: match[2], declarations });
  }
  return result;
}

export function block(css: string, selector: string): Block {
  const found = blocks(css).find((b) => b.selector === selector);
  if (!found) throw new Error(`missing block ${selector}`);
  return found;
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
