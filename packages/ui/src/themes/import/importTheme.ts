import { Problems, isObject, readThemeJson, validateTheme, type JsonObject, type ThemeResult } from "../format";
import type { Importer } from "./common";
import { plainJson } from "./jsonc";
import { importOmp } from "./omp";
import { importOrca } from "./orca";
import { importVscode } from "./vscode";

export type ThemeFormat = "aidex" | "orca" | "omp" | "vscode";

const IMPORTERS: Record<ThemeFormat, Importer> = {
  aidex: validateTheme,
  orca: importOrca,
  omp: importOmp,
  vscode: importVscode,
};

/** Tells the formats apart by the fields that only one of them has. */
export function themeFormat(file: JsonObject): ThemeFormat | null {
  const { colors } = file;
  if ("tokens" in file || ("terminal" in file && !("colors" in file) && !("id" in file))) return "orca";
  if ("schemaVersion" in file) return "aidex";
  const dotted = isObject(colors) && Object.keys(colors).some((key) => key.includes("."));
  if (dotted || "tokenColors" in file || "include" in file) return "vscode";
  return isObject(colors) ? "omp" : null;
}

/**
 * Reads a theme file of AiDEX, Orca, OMP or VS Code and returns it in the AiDEX format, or the problems with the
 * path of each field. `name` is for a file that has none: the name of the file, say. Only colors come out of it.
 */
export function importTheme(text: string, { name = "" }: { name?: string } = {}): ThemeResult {
  const problems = new Problems();
  const file = readThemeJson(text, problems, plainJson);
  if (problems.failed) return { ok: false, problems: problems.list };
  const format = isObject(file) ? themeFormat(file) : null;
  if (isObject(file) && format) return IMPORTERS[format](file, name, problems);
  problems.add("", "This is not a theme of AiDEX, Orca, OMP or VS Code.");
  return { ok: false, problems: problems.list };
}
