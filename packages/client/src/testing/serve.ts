// Serves the apps' static exports to browser tests, on loopback only: `bun serve.ts`.
import { createReadStream, statSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import { apps, e2ePort, exportDir } from "./serving";

const types: Record<string, string> = {
  ".css": "text/css",
  ".html": "text/html; charset=utf-8",
  ".ico": "image/x-icon",
  ".js": "text/javascript",
  ".json": "application/json",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".txt": "text/plain; charset=utf-8",
  ".woff2": "font/woff2",
};

/** The exported file a request names, or `null` when there is none. */
function resolve(host: string, url: string): string | null {
  const app = apps.find((name) => host.startsWith(`${name}.`));
  if (!app) return null;
  const root = exportDir(app);
  const { pathname } = new URL(url, "http://localhost");
  const file = path.join(root, decodeURIComponent(pathname === "/" ? "/index.html" : pathname));
  if (!file.startsWith(root + path.sep)) return null;
  return statSync(file, { throwIfNoEntry: false })?.isFile() ? file : null;
}

createServer((request, response) => {
  const file = resolve(request.headers.host ?? "", request.url ?? "/");
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    "content-type": types[path.extname(file)] ?? "application/octet-stream",
    "cache-control": "no-store",
  });
  createReadStream(file).pipe(response);
}).listen(e2ePort(), "127.0.0.1");
