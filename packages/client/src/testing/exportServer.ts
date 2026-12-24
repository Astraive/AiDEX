// Serves the apps' static exports to browser tests, each under its own host name.
import { createReadStream, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import path from "node:path";
import { apps, exportDir } from "./serving";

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
  try {
    const { pathname } = new URL(url, "http://localhost");
    const file = path.join(root, decodeURIComponent(pathname === "/" ? "/index.html" : pathname));
    if (!file.startsWith(root + path.sep)) return null;
    return statSync(file, { throwIfNoEntry: false })?.isFile() ? file : null;
  } catch {
    // An address that is no path (`/%zz`, `/%00`) names no file either.
    return null;
  }
}

/** A server that answers with an exported file or a 404, whatever is asked for. */
export const createExportServer = (): Server =>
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
  });
