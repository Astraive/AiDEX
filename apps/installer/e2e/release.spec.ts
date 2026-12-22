import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { exportDir, MOCK_MARKER } from "@aidex/client/testing";
import { expect, test } from "./fixtures";

test("the exported installer holds nothing of the mock host", ({ mockHost }) => {
  // The marker is what the check relies on, so prove it survives bundling.
  expect(mockHost).toContain(MOCK_MARKER);
  const root = exportDir("installer");
  const files = readdirSync(root, { recursive: true, withFileTypes: true }).filter((entry) =>
    entry.isFile(),
  );
  expect(files.length).toBeGreaterThan(0);
  const marked = files
    .map((entry) => path.join(entry.parentPath, entry.name))
    .filter((file) => readFileSync(file).includes(MOCK_MARKER));
  expect(marked).toEqual([]);
});
