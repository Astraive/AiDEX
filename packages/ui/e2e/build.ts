/**
 * Builds the gallery page into `dist/e2e/gallery`: the stylesheet through Tailwind, as the apps do, and the
 * components with Bun's bundler.
 */
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const PACKAGE = fileURLToPath(new URL("..", import.meta.url));
const OUT = join(PACKAGE, "dist", "e2e", "gallery");
const require = createRequire(join(PACKAGE, "package.json"));

rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });
execFileSync(
  process.execPath,
  ["build", "e2e/gallery/index.tsx", "--outdir", OUT, "--splitting", "--production"],
  { cwd: PACKAGE, stdio: ["ignore", "ignore", "inherit"] },
);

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
