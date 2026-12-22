// Starts the server browser tests read the exports from, on loopback only: `bun serve.ts`.
import { createExportServer } from "./exportServer";
import { e2ePort } from "./serving";

createExportServer().listen(e2ePort(), "127.0.0.1");
