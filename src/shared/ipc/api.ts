/**
 * HospitalDirectoryApi — single source of truth for the renderer transport API.
 *
 * This interface is the authoritative contract between the Tauri transport and the renderer.
 * - The Tauri transport (src/renderer/services/tauri-api.ts) maps every method to a Rust
 *   command name and is typed against this interface, so a missing or mis-typed method
 *   fails `tsc` immediately.
 * - The renderer ambient declaration derives `window.hospitalDirectory` from this interface
 *   (tsconfig.app.json) so any renderer call-site that diverges also fails typecheck.
 *
 * Command-name strings are intentionally kept out of this file — they live in the transport.
 *
 * Do NOT import transport command names or desktop internals here. Only shared payload types.
 */
import type {
  AutoBackupFailureEvent,
  BackupListItem,
  BootstrapData,
  BootstrapResult,
  ContactRecord,
  CsvImportPolicySelection,
  CsvImportPreviewWithConflicts,
  CsvImportCounts,
  CsvImportResult,
  EditableAppSettings,
  EditableContactRecord,
  ExportContactsResult,
  ImportContactsResult,
  PickAndImportDatasetResult,
  JsonFileImportResult,
  ResetContactsResult,
  SaveContactResult
} from "../types/contact.js";
import type { BeeperRecord, BeeperTeam, BeeperTeamMembership, EditableBeeperRecord, EditableBeeperTeam, EditableImportedBeeperRecord, ImportedBeeperRecord } from "../schemas/beeper.schema.js";
import type { MergeContactsOverrides } from "../schemas/merge-contacts.schema.js";
import type { NameMergePreview, NameMergeResult } from "../schemas/name-merge.schema.js";
import type { DuplicateDetectionResult } from "../types/duplicate.js";

export interface HospitalDirectoryApi {
  // Bootstrap & data
  getBootstrapData: () => Promise<BootstrapResult>;

  // Settings
  getSettingsDefaults: () => Promise<EditableAppSettings>;
  saveSettings: (settings: EditableAppSettings) => Promise<EditableAppSettings>;
  browseForPath: (type: "dataFile" | "backupDirectory") => Promise<string | null>;

  // Contacts — CRUD
  createRecord: (record: EditableContactRecord) => Promise<SaveContactResult>;
  updateRecord: (recordId: string, record: EditableContactRecord) => Promise<SaveContactResult>;
  deleteRecord: (recordId: string) => Promise<BootstrapData>;

  // Backups
  // The resolved absolute backup path is main-process-only — no renderer
  // caller needs it. See contacts.ipc.ts createBackup handler. (OIR-276)
  createBackup: () => Promise<void>;
  listBackups: () => Promise<BackupListItem[]>;
  // Takes a bare backup file name (as returned by listBackups()'s fileName
  // field) rather than an absolute path — the renderer never resolves or
  // sees the real backup directory location. The main process resolves the
  // fileName against the canonical backup directory and rejects any name
  // containing path separators or "..". (OIR-276)
  restoreBackup: (backupFileName: string) => Promise<ImportContactsResult>;

  // Dataset import/export
  exportDataset: () => Promise<ExportContactsResult | null>;
  resetDataset: () => Promise<ResetContactsResult>;
  recoverAuditLog: () => Promise<void>;

  // CSV import
  previewCsvImport: () => Promise<CsvImportPreviewWithConflicts | null>;
  cancelCsvImportPreview: (importToken?: string) => Promise<void>;
  importCsvDataset: (importToken: string, policies?: CsvImportPolicySelection[]) => Promise<CsvImportResult>;
  resolveCsvImportCounts: (importToken: string, policies?: CsvImportPolicySelection[]) => Promise<CsvImportCounts>;

  // Unified single-picker import entry point. Opens one native
  // dialog and dispatches by extension to the JSON preview or CSV preview flow.
  pickAndImportDataset: () => Promise<PickAndImportDatasetResult>;
  confirmJsonImport: (importToken: string) => Promise<JsonFileImportResult>;
  cancelJsonImport: (importToken: string) => Promise<void>;

  // Beepers — manual registry
  listBeepers: () => Promise<BeeperRecord[]>;
  addBeeper: (record: EditableBeeperRecord) => Promise<BeeperRecord>;
  updateBeeper: (id: string, record: EditableBeeperRecord) => Promise<BeeperRecord>;
  deleteBeeper: (id: string) => Promise<void>;

  // Beepers — ODS-imported
  listImportedBeepers: () => Promise<ImportedBeeperRecord[]>;
  updateImportedBeeper: (id: string, record: EditableImportedBeeperRecord) => Promise<ImportedBeeperRecord>;

  // Beepers — teams and many-to-many memberships
  listBeeperTeams: () => Promise<BeeperTeam[]>;
  listBeeperTeamMemberships: () => Promise<BeeperTeamMembership[]>;
  addBeeperTeam: (team: EditableBeeperTeam) => Promise<BeeperTeam>;
  updateBeeperTeam: (id: string, team: EditableBeeperTeam) => Promise<BeeperTeam>;
  deleteBeeperTeam: (id: string) => Promise<void>;
  setBeeperTeamMembers: (teamId: string, beeperIds: string[]) => Promise<BeeperTeamMembership[]>;

  // Duplicate detection & merge
  detectDuplicates: () => Promise<DuplicateDetectionResult>;
  mergeContacts: (req: {
    keepId: string;
    discardId: string;
    overrides?: MergeContactsOverrides;
  }) => Promise<ContactRecord>;
  previewNameMerge: () => Promise<NameMergePreview>;
  confirmNameMerge: (fingerprint: string) => Promise<NameMergeResult>;

  // Push events from main → renderer
  onAutoBackupFailure: (listener: (event: AutoBackupFailureEvent) => void) => () => void;
}
