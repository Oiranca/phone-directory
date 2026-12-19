/**
 * Reference half of the Electron/Tauri spreadsheet-import parity check.
 *
 * Every workbook under src-tauri/tests/fixtures/spreadsheet-parity is run
 * through the Electron parser and compared with the golden file stored beside
 * it. The Rust tests in src-tauri/src/spreadsheet_import/parity_tests.rs replay the same
 * workbooks through the Tauri parser against the same golden files, so a
 * golden only stays green while both parsers agree.
 *
 * Refresh the fixtures and goldens (see README.md in this directory):
 *
 *   SPREADSHEET_PARITY_CAPTURE_DIR=<dir> pnpm exec vitest run \
 *     -c scripts/tauri-spreadsheet-parity/vitest.capture.config.ts
 *   SPREADSHEET_PARITY_CAPTURE_DIR=<dir> UPDATE_SPREADSHEET_PARITY=1 \
 *     pnpm exec vitest run scripts/tauri-spreadsheet-parity
 */
// @vitest-environment node
import nodeFs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it } from "vitest";
import XLSX from "xlsx";
import { buildSpreadsheetImportPreview, normalizeWorkbookRowsFromFile } from "../../src/main/services/spreadsheet-import.service.js";
import {
  buildStableExternalId,
  resolveServiceRowLabel,
  stripPlantaPrefix
} from "../../src/main/services/spreadsheet-parsers.js";
import {
  aliasesFromLabel,
  clean,
  detectPrivacy,
  extractNumbers,
  hasLetters,
  hasPhoneLikeNumber,
  inferAreaFromLabel,
  isExcludedLabel,
  looksLikeDateValue,
  normalizeAscii,
  normalizeDisplayNameForMerge,
  normalizeMarker,
  parseSiNoFlag,
  prettifyLabel
} from "../../src/main/services/spreadsheet-normalize.js";
import { CELL_WORKBOOKS, GENERAL_FORMAT_NUMBERS, HANDMADE_WORKBOOKS, HELPER_TEXT_INPUTS } from "./authored-cases.js";

XLSX.set_fs(nodeFs);

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesRoot = path.resolve(here, "../../src-tauri/tests/fixtures/spreadsheet-parity");
const electronDir = path.join(fixturesRoot, "electron");
const variantsDir = path.join(fixturesRoot, "variants");
const cellsDir = path.join(fixturesRoot, "cells");
const handmadeDir = path.join(fixturesRoot, "handmade");
const helpersGoldenPath = path.join(fixturesRoot, "helpers.golden.json");
const legacyFixturePath = path.resolve(here, "../../src/main/services/__fixtures__/agenda-confidencial.ods");

const updating = process.env.UPDATE_SPREADSHEET_PARITY === "1";
const captureDir = process.env.SPREADSHEET_PARITY_CAPTURE_DIR;
const WORKBOOK_EXTENSIONS = new Set([".ods", ".xls", ".xlsx"]);
const scratchDir = nodeFs.mkdtempSync(path.join(os.tmpdir(), "spreadsheet-parity-"));

afterAll(() => {
  nodeFs.rmSync(scratchDir, { recursive: true, force: true });
});

type Outcome = { ok: unknown } | { error: string };
type Golden = { sourceName: string; outcome: Outcome };

const isWorkbook = (fileName: string) => WORKBOOK_EXTENSIONS.has(path.extname(fileName).toLowerCase());

const listWorkbooks = (dir: string) =>
  nodeFs.existsSync(dir) ? nodeFs.readdirSync(dir).filter(isWorkbook).sort() : [];

const goldenPathFor = (workbookPath: string) => `${workbookPath}.golden.json`;

const writeJson = (filePath: string, value: unknown) =>
  nodeFs.writeFileSync(filePath, `${JSON.stringify(value, null, 1)}\n`);

/** Runs the Electron parser on `bytes` as if the file were named `sourceName`. */
const referenceOutcome = (bytes: Buffer, sourceName: string): Outcome => {
  const dir = nodeFs.mkdtempSync(path.join(scratchDir, "case-"));
  const filePath = path.join(dir, sourceName);
  nodeFs.writeFileSync(filePath, bytes);

  try {
    return { ok: JSON.parse(JSON.stringify(normalizeWorkbookRowsFromFile(filePath))) };
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) };
  }
};

const PREVIEW_EDITOR = "Editor de prueba";
const PREVIEW_FIELDS = [
  "fileName",
  "totalRowCount",
  "validRowCount",
  "invalidRowCount",
  "warningCount",
  "recordCount",
  "typeCounts",
  "areaCounts",
  "rowIssues",
  "warnings",
  "previewRows",
  "detectedFormat",
  "detectionConfidence",
  "beepersSkippedRowCount",
  "socialHandleSkippedRowCount",
  "parsedBeepersCellCount",
  "incomingBeeperRecordCount"
] as const;

const previewGoldenPathFor = (workbookPath: string) => `${workbookPath}.preview.golden.json`;

/**
 * The Electron importer still writes the confidential / noPatientSharing flags
 * on every phone. The Tauri importer no longer does, so the preview contract
 * leaves them out; Electron is removed along with this file's reference side.
 */
const withoutLegacyPhoneFlags = <T extends { contactMethods: { phones: object[] } }>(record: T): T => {
  const strip = ({ confidential: _c, noPatientSharing: _n, ...rest }: Record<string, unknown>) => rest;
  const phones = (record.contactMethods.phones as Record<string, unknown>[]).map((phone) => {
    const externalNumbers = phone.externalNumbers as Record<string, unknown>[] | undefined;
    return { ...strip(phone), ...(externalNumbers ? { externalNumbers: externalNumbers.map(strip) } : {}) };
  });
  return { ...record, contactMethods: { ...record.contactMethods, phones } };
};

/**
 * Records and preview the Electron importer builds from the workbook's rows,
 * without the audit stamps, which carry the time of the run.
 */
const referencePreview = async (bytes: Buffer, sourceName: string) => {
  const dir = nodeFs.mkdtempSync(path.join(scratchDir, "preview-"));
  const filePath = path.join(dir, sourceName);
  nodeFs.writeFileSync(filePath, bytes);
  const { dataset, preview } = await buildSpreadsheetImportPreview(filePath, PREVIEW_EDITOR);
  const records = dataset.records.map(({ audit: _audit, ...record }) => withoutLegacyPhoneFlags(record));
  const previewFields = Object.fromEntries(PREVIEW_FIELDS.map((field) => [field, preview[field]]));

  return JSON.parse(JSON.stringify({ records, preview: previewFields })) as unknown;
};

/** Workbooks whose rows are also followed through to records and preview. */
const previewWorkbooks = (dir: string) =>
  listWorkbooks(dir).filter((fileName) => {
    const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(path.join(dir, fileName)), "utf-8")) as Golden;
    return "ok" in golden.outcome;
  });

const writePreviewGoldens = async (dirs: string[]) => {
  for (const dir of dirs) {
    for (const fileName of previewWorkbooks(dir)) {
      const workbookPath = path.join(dir, fileName);
      const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(workbookPath), "utf-8")) as Golden;
      writeJson(previewGoldenPathFor(workbookPath), await referencePreview(nodeFs.readFileSync(workbookPath), golden.sourceName));
    }
  }
};

const resetDir = (dir: string) => {
  nodeFs.rmSync(dir, { recursive: true, force: true });
  nodeFs.mkdirSync(dir, { recursive: true });
};

const writeFixture = (dir: string, fileName: string, sourceName: string, bytes: Buffer) => {
  const workbookPath = path.join(dir, fileName);
  nodeFs.writeFileSync(workbookPath, bytes);
  writeJson(goldenPathFor(workbookPath), { sourceName, outcome: referenceOutcome(bytes, sourceName) } satisfies Golden);
};

/**
 * True when the Electron parser rejects `bytes` before handing them to SheetJS.
 * The suites feed some hand-built archives to a mocked SheetJS; the real one
 * never returns on them, so only their preflight rejections can be golden.
 */
const isRejectedBeforeParsing = (bytes: Buffer, sourceName: string) => {
  const originalReadFile = XLSX.readFile;
  let reachedParser = false;
  XLSX.readFile = (() => {
    reachedParser = true;
    throw new Error("parser reached");
  }) as typeof originalReadFile;

  try {
    referenceOutcome(bytes, sourceName);
  } finally {
    XLSX.readFile = originalReadFile;
  }

  return !reachedParser;
};

const importCapturedFixtures = (fromDir: string) => {
  resetDir(electronDir);

  for (const fileName of listWorkbooks(fromDir)) {
    const id = path.parse(fileName).name;
    const sourceName = nodeFs.readFileSync(path.join(fromDir, `${id}.source-name`), "utf-8");
    const bytes = nodeFs.readFileSync(path.join(fromDir, fileName));
    const wasParsed = nodeFs.existsSync(path.join(fromDir, `${id}.parsed`));

    if (wasParsed || isRejectedBeforeParsing(bytes, sourceName)) {
      writeFixture(electronDir, fileName, sourceName, bytes);
    }
  }

  const legacyName = path.basename(legacyFixturePath);
  writeFixture(electronDir, legacyName, legacyName, nodeFs.readFileSync(legacyFixturePath));
};

/**
 * Re-saves every importable Electron fixture as ODS and XLS, so the two other
 * container formats are read from the same sheet content.
 */
const writeFormatVariants = () => {
  resetDir(variantsDir);

  for (const fileName of listWorkbooks(electronDir)) {
    const workbookPath = path.join(electronDir, fileName);
    const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(workbookPath), "utf-8")) as Golden;

    if (!("ok" in golden.outcome)) {
      continue;
    }

    const workbook = XLSX.read(nodeFs.readFileSync(workbookPath), { dense: true });
    const { name: id, ext } = path.parse(fileName);
    const sourceStem = path.parse(golden.sourceName).name;

    for (const bookType of ["ods", "xls"] as const) {
      if (ext.toLowerCase() === `.${bookType}`) {
        continue;
      }

      const bytes = XLSX.write(workbook, { bookType, type: "buffer", compression: true }) as Buffer;
      writeFixture(variantsDir, `${id}.${bookType}`, `${sourceStem}.${bookType}`, bytes);
    }
  }
};

const writeCellWorkbooks = () => {
  resetDir(cellsDir);

  for (const { name, sheets } of CELL_WORKBOOKS) {
    const workbook = XLSX.utils.book_new();

    for (const sheet of sheets) {
      XLSX.utils.book_append_sheet(workbook, XLSX.utils.aoa_to_sheet(sheet.data), sheet.name);
    }

    for (const bookType of ["xlsx", "ods", "xls"] as const) {
      const bytes = XLSX.write(workbook, { bookType, type: "buffer", compression: true }) as Buffer;
      writeFixture(cellsDir, `${name}.${bookType}`, `${name}.${bookType}`, bytes);
    }
  }
};

const writeHandmadeWorkbooks = () => {
  resetDir(handmadeDir);

  for (const { fileName, entries } of HANDMADE_WORKBOOKS) {
    const archive = XLSX.CFB.utils.cfb_new();

    for (const [entryPath, content] of entries) {
      XLSX.CFB.utils.cfb_add(archive, `/${entryPath}`, Buffer.from(content, "utf-8"));
    }

    const bytes = XLSX.CFB.write(archive, { fileType: "zip", type: "buffer", compression: true }) as Buffer;
    writeFixture(handmadeDir, fileName, fileName, bytes);
  }
};

/** Every distinct string cell in the fixture corpus, as extra helper input. */
const harvestCorpusStrings = () => {
  const strings = new Set<string>();

  for (const dir of [electronDir, cellsDir]) {
    for (const fileName of listWorkbooks(dir)) {
      const workbookPath = path.join(dir, fileName);
      const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(workbookPath), "utf-8")) as Golden;

      // SheetJS never returns on some of the hand-built archives.
      if (!("ok" in golden.outcome)) {
        continue;
      }

      const workbook = XLSX.read(nodeFs.readFileSync(workbookPath), { dense: true });

      for (const sheetName of workbook.SheetNames) {
        strings.add(sheetName);
        const rows = XLSX.utils.sheet_to_json(workbook.Sheets[sheetName]!, { header: 1, raw: false, defval: "" }) as unknown[][];
        rows.forEach((row) => row.forEach((value) => strings.add(String(value ?? ""))));
      }
    }
  }

  return [...strings].sort();
};

const buildHelperGoldens = () => {
  const texts = [...new Set([...HELPER_TEXT_INPUTS, ...harvestCorpusStrings()])];
  const table = <T>(fn: (input: string) => T) => texts.map((input) => [input, fn(input)] as const);

  return {
    clean: table(clean),
    hasLetters: table(hasLetters),
    normalizeAscii: table(normalizeAscii),
    normalizeMarker: table(normalizeMarker),
    normalizeDisplayNameForMerge: table(normalizeDisplayNameForMerge),
    extractNumbers: table((input) => extractNumbers(input)),
    extractNumbersMinThree: table((input) => extractNumbers(input, 3)),
    detectPrivacy: table(detectPrivacy),
    parseSiNoFlag: table(parseSiNoFlag),
    looksLikeDateValue: table(looksLikeDateValue),
    hasPhoneLikeNumber: table(hasPhoneLikeNumber),
    aliasesFromLabel: table(aliasesFromLabel),
    isExcludedLabel: table(isExcludedLabel),
    prettifyLabel: table(prettifyLabel),
    inferAreaFromLabel: table((input) => inferAreaFromLabel(input) ?? null),
    stripPlantaPrefix: table(stripPlantaPrefix),
    buildStableExternalId: table((input) => buildStableExternalId(input.split("|"))),
    resolveServiceRowLabel: table((input) => resolveServiceRowLabel(input.split("|").map(clean))),
    // Inputs travel as text so no JSON reader can round them differently.
    generalFormat: GENERAL_FORMAT_NUMBERS.map((value) => [String(value), XLSX.SSF.format("General", value) as string] as const)
  };
};

if (updating) {
  if (captureDir) {
    importCapturedFixtures(captureDir);
  }

  writeFormatVariants();
  writeCellWorkbooks();
  writeHandmadeWorkbooks();
  writeJson(helpersGoldenPath, buildHelperGoldens());
  await writePreviewGoldens([cellsDir, handmadeDir]);
}

describe("Electron reference output for the Tauri spreadsheet parity fixtures", () => {
  for (const dir of [electronDir, variantsDir, cellsDir, handmadeDir]) {
    const label = path.basename(dir);
    const workbooks = listWorkbooks(dir);

    it(`has ${label} fixtures to check`, () => {
      expect(workbooks.length).toBeGreaterThan(0);
    });

    it.each(workbooks)(`${label}/%s matches its golden file`, (fileName) => {
      const workbookPath = path.join(dir, fileName);
      const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(workbookPath), "utf-8")) as Golden;

      expect(referenceOutcome(nodeFs.readFileSync(workbookPath), golden.sourceName)).toEqual(golden.outcome);
    });
  }

  for (const dir of [cellsDir, handmadeDir]) {
    it.each(previewWorkbooks(dir))(`${path.basename(dir)}/%s matches its preview golden file`, async (fileName) => {
      const workbookPath = path.join(dir, fileName);
      const golden = JSON.parse(nodeFs.readFileSync(goldenPathFor(workbookPath), "utf-8")) as Golden;
      const expected = JSON.parse(nodeFs.readFileSync(previewGoldenPathFor(workbookPath), "utf-8")) as unknown;

      expect(await referencePreview(nodeFs.readFileSync(workbookPath), golden.sourceName)).toEqual(expected);
    });
  }

  it("matches the helper golden file", () => {
    const golden = JSON.parse(nodeFs.readFileSync(helpersGoldenPath, "utf-8")) as unknown;

    expect(JSON.parse(JSON.stringify(buildHelperGoldens()))).toEqual(golden);
  });
});
