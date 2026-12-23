import assert from "node:assert/strict";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { request } from "node:http";
import type { AddressInfo } from "node:net";
import path from "node:path";
import { describe, it } from "node:test";
import { createExportServer } from "./exportServer";
import { exportDir } from "./serving";

/** The status `target`, sent exactly as written, is answered with. */
const ask = (port: number, target: string, host = "desktop.localhost") =>
  new Promise<number | undefined>((resolve, reject) => {
    request({ host: "127.0.0.1", port, path: target, headers: { host } }, (response) => {
      response.resume();
      resolve(response.statusCode);
    })
      .on("error", reject)
      .end();
  });

describe("the server of the static exports", () => {
  it("answers whatever names no exported file with a 404, and keeps answering", async () => {
    const server = createExportServer().listen(0, "127.0.0.1");
    await once(server, "listening");
    const { port } = server.address() as AddressInfo;
    try {
      for (const target of ["/%zz", "/%00", "/missing.js"])
        assert.equal(await ask(port, target), 404, target);

      // One folder up from the export, and there whether or not the export was built.
      assert.ok(existsSync(path.join(exportDir("desktop"), "../package.json")));
      for (const target of ["/../package.json", "/%2e%2e/package.json", "/..%2fpackage.json"])
        assert.equal(await ask(port, target), 404, target);

      assert.equal(await ask(port, "/", "localhost"), 404);
    } finally {
      server.close();
    }
  });
});
