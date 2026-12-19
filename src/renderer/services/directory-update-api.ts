import { invoke } from "@tauri-apps/api/core";

export type DirectoryUpdateCheck =
  | { status: "not-configured" }
  | { status: "unavailable"; message: string }
  | { status: "up-to-date"; release: string }
  | { status: "available"; release: string };

// Tauri-only: directory updates have no Electron counterpart.
export const checkDirectoryUpdate = (): Promise<DirectoryUpdateCheck> =>
  invoke<DirectoryUpdateCheck>("check_directory_update");
