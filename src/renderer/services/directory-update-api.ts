import { invoke } from "@tauri-apps/api/core";
import type { JsonFileImportResult, JsonImportPreview } from "../../shared/types/contact";

export type DirectoryUpdateCheck =
  | { status: "not-configured" }
  | { status: "unavailable"; message: string }
  | { status: "up-to-date"; release: string }
  | { status: "available"; release: string };

// Tauri-only: directory updates have no Electron counterpart.
export const checkDirectoryUpdate = (): Promise<DirectoryUpdateCheck> =>
  invoke<DirectoryUpdateCheck>("check_directory_update");

export interface DirectoryUpdatePreview {
  release: string;
  preview: JsonImportPreview;
}

export const previewDirectoryUpdate = (): Promise<DirectoryUpdatePreview> =>
  invoke<DirectoryUpdatePreview>("preview_directory_update");

export const confirmDirectoryUpdate = (release: string, importToken: string): Promise<JsonFileImportResult> =>
  invoke<JsonFileImportResult>("confirm_directory_update", { release, importToken });
