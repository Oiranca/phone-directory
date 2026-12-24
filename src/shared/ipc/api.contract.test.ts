/**
 * HospitalDirectoryApi contract tests
 *
 * 1. Command registration — every Tauri command the renderer invokes
 *    (TAURI_COMMANDS) is registered in the Rust `generate_handler!` list in
 *    src-tauri/src/main.rs, and no two methods share a command. A method whose
 *    command is renamed or dropped on the Rust side fails here instead of at
 *    runtime in the packaged app.
 * 2. API method list completeness — API_METHOD_MAP is exhaustive at compile time
 *    (Record<keyof HospitalDirectoryApi, true>); the runtime assertions confirm
 *    every invokable method has exactly one command.
 * 3. Renderer mock helper — a mock typed as HospitalDirectoryApi compiles and
 *    satisfies the interface (type-level; if HospitalDirectoryApi changes this
 *    block fails tsc).
 */

import fs from "node:fs";
import path from "node:path";
import { describe, it, expect, vi } from "vitest";
import type { HospitalDirectoryApi } from "./api.js";
import { TAURI_COMMANDS } from "../../renderer/services/tauri-api.js";

// ---------------------------------------------------------------------------
// Compile-time-exhaustive method map
//
// Record<keyof HospitalDirectoryApi, true> requires every key of the interface
// to appear exactly once as a property. If HospitalDirectoryApi gains a method
// and this map is not updated, tsc errors: "Property 'newMethod' is missing in
// type '...' but required in type 'Record<keyof HospitalDirectoryApi, true>'".
// An extra or misspelled key is also a tsc error.
//
// API_METHODS is derived at runtime — no manual count ever needed.
// ---------------------------------------------------------------------------

const API_METHOD_MAP: Record<keyof HospitalDirectoryApi, true> = {
  getBootstrapData:      true,
  getSettingsDefaults:   true,
  saveSettings:          true,
  browseForPath:         true,
  createRecord:          true,
  updateRecord:          true,
  deleteRecord:          true,
  createBackup:          true,
  listBackups:           true,
  restoreBackup:         true,
  exportDataset:         true,
  resetDataset:          true,
  recoverAuditLog:       true,
  previewCsvImport:      true,
  cancelCsvImportPreview: true,
  importCsvDataset:      true,
  resolveCsvImportCounts: true,
  pickAndImportDataset:  true,
  confirmJsonImport:     true,
  cancelJsonImport:      true,
  listBeepers:           true,
  addBeeper:             true,
  updateBeeper:          true,
  deleteBeeper:          true,
  listImportedBeepers:   true,
  updateImportedBeeper:  true,
  listBeeperTeams:       true,
  listBeeperTeamMemberships: true,
  addBeeperTeam:         true,
  updateBeeperTeam:      true,
  deleteBeeperTeam:      true,
  setBeeperTeamMembers:  true,
  detectDuplicates:      true,
  mergeContacts:         true,
  previewNameMerge:      true,
  confirmNameMerge:      true,
  onAutoBackupFailure:   true
};

const API_METHODS = Object.keys(API_METHOD_MAP) as Array<keyof HospitalDirectoryApi>;

// ---------------------------------------------------------------------------
// 1. Command registration
//
// Reads the command names out of the `generate_handler![...]` macro in the Rust
// entry point. Source text, not a compiled artefact: it needs no Rust toolchain
// and cannot go stale.
// ---------------------------------------------------------------------------

const MAIN_RS = path.resolve(__dirname, "..", "..", "..", "src-tauri", "src", "main.rs");

const registeredCommands = (): Set<string> => {
  const source = fs.readFileSync(MAIN_RS, "utf8");
  const macro = /generate_handler!\s*\[([^\]]*)\]/.exec(source);
  if (!macro?.[1]) {
    throw new Error("generate_handler! list not found in src-tauri/src/main.rs");
  }
  return new Set(
    macro[1]
      .split(",")
      .map((name) => name.trim())
      .filter(Boolean)
  );
};

const INVOKABLE_METHODS = API_METHODS.filter(
  (method): method is Exclude<keyof HospitalDirectoryApi, "onAutoBackupFailure"> =>
    method !== "onAutoBackupFailure"
);

describe("Command registration — every renderer-invokable method has a registered Tauri command", () => {
  it("INVOKABLE_METHODS is non-empty (not an accidentally empty derivation)", () => {
    expect(INVOKABLE_METHODS.length).toBeGreaterThan(0);
  });

  it("the generate_handler! list is non-empty", () => {
    expect(registeredCommands().size).toBeGreaterThan(0);
  });

  it.each(INVOKABLE_METHODS)("%s maps to a command registered in main.rs", (method) => {
    expect(registeredCommands().has(TAURI_COMMANDS[method])).toBe(true);
  });

  it("no two methods share a command", () => {
    const commands = INVOKABLE_METHODS.map((method) => TAURI_COMMANDS[method]);
    expect(new Set(commands).size).toBe(commands.length);
  });
});

// ---------------------------------------------------------------------------
// 2. API method list completeness
// ---------------------------------------------------------------------------

describe("API method completeness", () => {
  it("API_METHODS is non-empty (not an accidentally empty derivation)", () => {
    expect(API_METHODS.length).toBeGreaterThan(0);
  });

  it("every method but the push subscription has a command", () => {
    // onAutoBackupFailure is the only method backed by an event, not a command.
    expect(Object.keys(TAURI_COMMANDS).length).toBe(API_METHODS.length - 1);
  });
});

// ---------------------------------------------------------------------------
// 3. Renderer mock helper — type-level test
//
// This is the canonical pattern for mocking window.hospitalDirectory in
// renderer tests. If HospitalDirectoryApi changes signature, this block
// fails tsc before any runtime test runs.
// ---------------------------------------------------------------------------

describe("Renderer mock helper — typed as HospitalDirectoryApi", () => {
  it("allows constructing a full mock typed as HospitalDirectoryApi", () => {
    // TypeScript enforces that this object literal satisfies HospitalDirectoryApi —
    // any method missing, renamed, or with wrong arity is a compile error.
    const mockApi: HospitalDirectoryApi = {
      getBootstrapData:    vi.fn(),
      getSettingsDefaults: vi.fn(),
      saveSettings:        vi.fn(),
      browseForPath:       vi.fn(),
      createRecord:        vi.fn(),
      updateRecord:        vi.fn(),
      deleteRecord:        vi.fn(),
      createBackup:        vi.fn(),
      listBackups:         vi.fn(),
      restoreBackup:       vi.fn(),
      exportDataset:       vi.fn(),
      resetDataset:        vi.fn(),
      recoverAuditLog:     vi.fn(),
      previewCsvImport:    vi.fn(),
      cancelCsvImportPreview: vi.fn(),
      importCsvDataset:    vi.fn(),
      resolveCsvImportCounts: vi.fn(),
      pickAndImportDataset: vi.fn(),
      confirmJsonImport:   vi.fn(),
      cancelJsonImport:    vi.fn(),
      listBeepers:         vi.fn(),
      addBeeper:           vi.fn(),
      updateBeeper:        vi.fn(),
      deleteBeeper:        vi.fn(),
      listImportedBeepers: vi.fn(),
      updateImportedBeeper: vi.fn(),
      listBeeperTeams:      vi.fn(),
      listBeeperTeamMemberships: vi.fn(),
      addBeeperTeam:        vi.fn(),
      updateBeeperTeam:     vi.fn(),
      deleteBeeperTeam:     vi.fn(),
      setBeeperTeamMembers: vi.fn(),
      detectDuplicates:    vi.fn(),
      mergeContacts:       vi.fn(),
      previewNameMerge:    vi.fn(),
      confirmNameMerge:    vi.fn(),
      onAutoBackupFailure: vi.fn().mockReturnValue(() => undefined)
    };

    // Runtime: every declared property is a function
    for (const method of API_METHODS) {
      expect(typeof mockApi[method]).toBe("function");
    }
  });
});
