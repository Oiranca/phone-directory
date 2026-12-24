import { describe, expect, it, vi } from "vitest";
import type { AutoBackupFailureEvent, EditableContactRecord } from "../../shared/types/contact.js";
import type { HospitalDirectoryApi } from "../../shared/ipc/api.js";
import { createTauriHospitalDirectoryApi, TAURI_COMMANDS, type TauriTransport } from "./tauri-api.js";

const createTransport = () => {
  const invoke = vi.fn<TauriTransport["invoke"]>();
  const listen = vi.fn<TauriTransport["listen"]>();
  return { invoke, listen };
};

describe("createTauriHospitalDirectoryApi", () => {
  it("sends record identifiers separately from record payloads", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce({});
    const api = createTauriHospitalDirectoryApi(transport);
    const record = {} as EditableContactRecord;

    await api.updateRecord("record-1", record);

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.updateRecord, { recordId: "record-1", record });
  });

  it("uses Tauri's camel-case pathType argument", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce(null);
    const api = createTauriHospitalDirectoryApi(transport);

    await api.browseForPath("dataFile");

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.browseForPath, { pathType: "dataFile" });
  });

  it("uses an empty policy list when importing CSV without a selection", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce({});
    const api = createTauriHospitalDirectoryApi(transport);

    await api.importCsvDataset("csv-token");

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.importCsvDataset, {
      importToken: "csv-token",
      policies: []
    });
  });

  it("omits an optional import token when cancelling without one", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce(undefined);
    const api = createTauriHospitalDirectoryApi(transport);

    await api.cancelCsvImportPreview();

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.cancelCsvImportPreview, undefined);
  });

  it("sends the preview's fingerprint when confirming a name merge", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce({});
    const api = createTauriHospitalDirectoryApi(transport);

    await api.confirmNameMerge("abc");

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.confirmNameMerge, { fingerprint: "abc" });
  });

  it("rejects a name merge preview that does not have the agreed shape", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce({ groupCount: 1 });
    const api = createTauriHospitalDirectoryApi(transport);

    await expect(api.previewNameMerge()).rejects.toThrow();
  });

  it("keeps merge requests nested", async () => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce({});
    const api = createTauriHospitalDirectoryApi(transport);
    const request: Parameters<HospitalDirectoryApi["mergeContacts"]>[0] = {
      keepId: "keep",
      discardId: "discard",
      overrides: { displayName: "Survivor" }
    };

    await api.mergeContacts(request);

    expect(transport.invoke).toHaveBeenCalledWith(TAURI_COMMANDS.mergeContacts, { request });
  });

  it.each([
    ["getBootstrapData", () => [], TAURI_COMMANDS.getBootstrapData, undefined],
    ["saveSettings", () => [{ a: 1 }], TAURI_COMMANDS.saveSettings, { settings: { a: 1 } }],
    ["createRecord", () => [{ b: 2 }], TAURI_COMMANDS.createRecord, { record: { b: 2 } }],
    ["deleteRecord", () => ["r1"], TAURI_COMMANDS.deleteRecord, { recordId: "r1" }],
    ["restoreBackup", () => ["file.json"], TAURI_COMMANDS.restoreBackup, { backupFileName: "file.json" }],
    ["confirmJsonImport", () => ["t"], TAURI_COMMANDS.confirmJsonImport, { importToken: "t" }],
    ["cancelJsonImport", () => ["t"], TAURI_COMMANDS.cancelJsonImport, { importToken: "t" }],
    ["updateBeeper", () => ["b1", { c: 3 }], TAURI_COMMANDS.updateBeeper, { id: "b1", record: { c: 3 } }],
    ["setBeeperTeamMembers", () => ["t1", ["b1"]], TAURI_COMMANDS.setBeeperTeamMembers, { teamId: "t1", beeperIds: ["b1"] }]
  ] as const)("sends %s with its explicit command and named arguments", async (method, args, command, payload) => {
    const transport = createTransport();
    transport.invoke.mockResolvedValueOnce(undefined);
    const api = createTauriHospitalDirectoryApi(transport) as unknown as Record<string, (...input: unknown[]) => Promise<unknown>>;

    await api[method](...args());

    expect(transport.invoke).toHaveBeenCalledWith(command, payload);
  });

  it("propagates command rejections", async () => {
    const transport = createTransport();
    const failure = new Error("command failed");
    transport.invoke.mockRejectedValueOnce(failure);
    const api = createTauriHospitalDirectoryApi(transport);

    await expect(api.listBeepers()).rejects.toBe(failure);
  });

  it("unsubscribes after an async listener resolves following cleanup", async () => {
    const transport = createTransport();
    let resolveListen: ((unlisten: () => void) => void) | undefined;
    const unlisten = vi.fn();
    transport.listen.mockImplementation(
      () => new Promise((resolve) => {
        resolveListen = resolve;
      })
    );
    const listener = vi.fn();
    const api = createTauriHospitalDirectoryApi(transport);

    const unsubscribe = api.onAutoBackupFailure(listener);
    unsubscribe();
    resolveListen?.(unlisten);
    await Promise.resolve();

    expect(unlisten).toHaveBeenCalledOnce();
  });

  it("does not call an unsubscribed listener after async registration", async () => {
    const transport = createTransport();
    let handler: ((event: { payload: AutoBackupFailureEvent }) => void) | undefined;
    transport.listen.mockImplementation(async (_event, nextHandler) => {
      handler = nextHandler;
      return vi.fn();
    });
    const listener = vi.fn();
    const api = createTauriHospitalDirectoryApi(transport);

    const unsubscribe = api.onAutoBackupFailure(listener);
    unsubscribe();
    await Promise.resolve();
    handler?.({ payload: { message: "failed" } });

    expect(listener).not.toHaveBeenCalled();
  });

  it("starts automatic backups only after the failure listener is registered", async () => {
    const transport = createTransport();
    let resolveListen: ((unlisten: () => void) => void) | undefined;
    transport.listen.mockImplementation(() => new Promise((resolve) => { resolveListen = resolve; }));
    const api = createTauriHospitalDirectoryApi(transport);

    api.onAutoBackupFailure(vi.fn());
    expect(transport.invoke).not.toHaveBeenCalledWith("start_auto_backup");

    resolveListen?.(vi.fn());
    await Promise.resolve();

    expect(transport.invoke).toHaveBeenCalledWith("start_auto_backup");
  });

  it("reports a scheduler start failure through the registered listener", async () => {
    const transport = createTransport();
    transport.listen.mockResolvedValue(vi.fn());
    transport.invoke.mockRejectedValueOnce(new Error("scheduler unavailable"));
    const listener = vi.fn();
    const api = createTauriHospitalDirectoryApi(transport);

    api.onAutoBackupFailure(listener);
    await Promise.resolve();
    await Promise.resolve();

    expect(listener).toHaveBeenCalledWith({ message: "scheduler unavailable" });
  });

  it("reports the rejection reason when listener registration fails without starting automatic backups", async () => {
    const transport = createTransport();
    transport.listen.mockRejectedValueOnce("plugin:event|listen not allowed");
    const listener = vi.fn();
    const api = createTauriHospitalDirectoryApi(transport);

    api.onAutoBackupFailure(listener);
    await Promise.resolve();
    await Promise.resolve();

    expect(listener).toHaveBeenCalledWith({ message: "plugin:event|listen not allowed" });
    expect(transport.invoke).not.toHaveBeenCalled();
  });

  it("falls back to a generic reason when the rejection carries none", async () => {
    const transport = createTransport();
    transport.listen.mockRejectedValueOnce(undefined);
    const listener = vi.fn();
    const api = createTauriHospitalDirectoryApi(transport);

    api.onAutoBackupFailure(listener);
    await Promise.resolve();
    await Promise.resolve();

    expect(listener).toHaveBeenCalledWith({ message: "El programador de copias de seguridad automáticas no está disponible." });
  });
});
