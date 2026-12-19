import { invoke } from "@tauri-apps/api/core";
import type { JsonFileImportResult, JsonImportPreview } from "../../shared/types/contact";

export type DirectoryUpdateCheck =
  | { status: "not-configured" }
  | { status: "unavailable" }
  | { status: "up-to-date"; release: string }
  | { status: "deferred"; release: string }
  | { status: "skipped"; release: string }
  | { status: "available"; release: string };

export interface DirectoryUpdatePreview {
  release: string;
  preview: JsonImportPreview;
}

// The backend only stages a contacts or combined dataset, so a confirmed
// directory update always reloads from one of these.
export type DirectoryUpdateResult = Extract<JsonFileImportResult, { kind: "contacts-import" | "combined-import" }> & {
  // The data was replaced but the release could not be recorded as applied.
  recordFailed?: true;
};

// Tauri-only: directory updates have no Electron counterpart.
export const checkDirectoryUpdate = (): Promise<DirectoryUpdateCheck> =>
  invoke<DirectoryUpdateCheck>("check_directory_update");

export const previewDirectoryUpdate = (): Promise<DirectoryUpdatePreview> =>
  invoke<DirectoryUpdatePreview>("preview_directory_update");

export const confirmDirectoryUpdate = (release: string, importToken: string): Promise<DirectoryUpdateResult> =>
  invoke<DirectoryUpdateResult>("confirm_directory_update", { release, importToken });

export const cancelDirectoryUpdate = (importToken: string): Promise<void> =>
  invoke<void>("cancel_directory_update", { importToken });

/** Hides `release` until `untilMs` (unix milliseconds), across restarts. */
export const deferDirectoryUpdate = (release: string, untilMs: number): Promise<void> =>
  invoke<void>("defer_directory_update", { release, untilMs });

/** Stops offering `release` until a different one is published. */
export const skipDirectoryUpdate = (release: string): Promise<void> =>
  invoke<void>("skip_directory_update", { release });

/** Forgets a skipped version so the next check offers it again. */
export const clearSkippedDirectoryUpdate = (): Promise<void> =>
  invoke<void>("clear_skipped_directory_update");
