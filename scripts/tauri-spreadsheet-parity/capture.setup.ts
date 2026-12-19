/**
 * Vitest setup file used only by vitest.capture.config.ts.
 *
 * Copies every workbook the Electron spreadsheet tests hand to the reference
 * parser into SPREADSHEET_PARITY_CAPTURE_DIR, so the same bytes can be replayed
 * through the Tauri parser. The reference parser reads its source through
 * `fs.readFileSync`, which makes that call the one place that sees every
 * fixture, including the hand-built ZIP archives.
 *
 * Some suites replace `XLSX.readFile` with a mock to test the ZIP preflight on
 * archives that are not real workbooks. A fixture is marked `parsed` only when
 * the real `XLSX.readFile` ran on it, which lets the golden generator drop the
 * ones that only ever met a mock.
 */
import { createHash } from "node:crypto";
import nodeFs from "node:fs";
import path from "node:path";
import XLSX from "xlsx";

const captureDir = process.env.SPREADSHEET_PARITY_CAPTURE_DIR;
const WORKBOOK_EXTENSIONS = new Set([".ods", ".xls", ".xlsx"]);
const MAX_CAPTURED_BYTES = 256 * 1024;

if (captureDir) {
  nodeFs.mkdirSync(captureDir, { recursive: true });
  const originalReadFileSync = nodeFs.readFileSync;

  const idsByPath = new Map<string, string>();

  const capture = (filePath: string, bytes: Buffer) => {
    const extension = path.extname(filePath).toLowerCase();

    if (!WORKBOOK_EXTENSIONS.has(extension) || bytes.length > MAX_CAPTURED_BYTES) {
      return;
    }

    const sourceName = path.basename(filePath);
    const id = createHash("sha256").update(sourceName).update("\0").update(bytes).digest("hex").slice(0, 16);
    idsByPath.set(filePath, id);

    if (!nodeFs.existsSync(path.join(captureDir, `${id}${extension}`))) {
      nodeFs.writeFileSync(path.join(captureDir, `${id}${extension}`), bytes);
      nodeFs.writeFileSync(path.join(captureDir, `${id}.source-name`), sourceName);
    }
  };

  const markParsed = (filePath: string) => {
    const id = idsByPath.get(filePath);

    if (id) {
      nodeFs.writeFileSync(path.join(captureDir, `${id}.parsed`), "");
    }
  };

  nodeFs.readFileSync = ((...args: Parameters<typeof originalReadFileSync>) => {
    const result = originalReadFileSync(...args);

    if (typeof args[0] === "string" && Buffer.isBuffer(result)) {
      capture(args[0], result);
    }

    return result;
  }) as typeof originalReadFileSync;

  const originalReadFile = XLSX.readFile;
  XLSX.readFile = ((...args: Parameters<typeof originalReadFile>) => {
    markParsed(args[0]);
    return originalReadFile(...args);
  }) as typeof originalReadFile;
}
