import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../..");

/**
 * Runs the Electron spreadsheet-import suites with capture.setup.ts loaded, so
 * every workbook they build lands in SPREADSHEET_PARITY_CAPTURE_DIR.
 */
export default defineConfig({
  root: repoRoot,
  test: {
    environment: "node",
    include: ["src/main/services/spreadsheet-*.test.ts"],
    setupFiles: [path.join(here, "capture.setup.ts")]
  }
});
