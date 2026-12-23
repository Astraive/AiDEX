/**
 * Builds the gallery page into `dist/e2e/gallery`: the stylesheet through Tailwind, as the apps do, and the
 * components with Bun's bundler.
 */
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { exportProblems } from "../scripts/exportProblems";

const PACKAGE = fileURLToPath(new URL("..", import.meta.url));
const OUT = join(PACKAGE, "dist", "e2e", "gallery");
const require = createRequire(join(PACKAGE, "package.json"));

rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });
type Resolver = { onResolve(options: { filter: RegExp }, resolve: () => { path: string }): void };
declare const Bun: { build(options: object): Promise<{ success: boolean; logs: unknown[] }> };
const { success, logs } = await Bun.build({
  entrypoints: [join(PACKAGE, "e2e", "gallery", "index.tsx")],
  outdir: OUT,
  splitting: true,
  // The tests block or hold back single parts by their name.
  naming: { chunk: "[name]-[hash].[ext]" },
  minify: true,
  define: { "process.env.NODE_ENV": '"production"' },
  jsx: { runtime: "automatic", development: false },
  plugins: [
    {
      // The apps leave out the WebAssembly engine the diff library names (`resolveAlias` in next.config.ts).
      name: "no-webassembly",
      setup: (build: Resolver) =>
        build.onResolve({ filter: /^@shikijs\/engine-oniguruma(\/wasm-inlined)?$/ }, () => ({
          path: join(PACKAGE, "src", "lib", "no-webassembly.ts"),
        })),
    },
  ],
});
if (!success) throw new AggregateError(logs, "The gallery does not build");

type PostCss = (plugins: unknown[]) => { process(css: string, options: { from: string }): Promise<{ css: string }> };
const plugin = require.resolve("@tailwindcss/postcss");
const tailwind = createRequire(plugin)("@tailwindcss/postcss") as (options: { base: string }) => unknown;
const postcss = createRequire(plugin)("postcss") as PostCss;
const entry = join(PACKAGE, "src", "styles.css");
const { css } = await postcss([tailwind({ base: join(PACKAGE, "e2e") })]).process(readFileSync(entry, "utf8"), { from: entry });
writeFileSync(join(OUT, "styles.css"), css);
cpSync(join(PACKAGE, "src", "fonts"), join(OUT, "fonts"), { recursive: true });
writeFileSync(
  join(OUT, "index.html"),
  `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <title>AiDEX UI gallery</title>
    <link rel="stylesheet" href="styles.css" />
    <link rel="stylesheet" href="index.css" />
  </head>
  <body>
    <main id="root"></main>
    <script type="module" src="index.js"></script>
  </body>
</html>
`,
);

const wasm = exportProblems(OUT).filter((problem) => problem.includes("WebAssembly"));
if (wasm.length > 0) throw new Error(wasm.join("\n"));
