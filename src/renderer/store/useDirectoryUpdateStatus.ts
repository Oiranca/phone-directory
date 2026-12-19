import { create } from "zustand";
import type { DirectoryUpdateCheck } from "../services/directory-update-api";

interface DirectoryUpdateStatus {
  lastCheck: { at: number; result: DirectoryUpdateCheck } | null;
  /** Runs a check now; a no-op until the scheduler is mounted. */
  checkNow: () => void;
}

export const useDirectoryUpdateStatus = create<DirectoryUpdateStatus>(() => ({
  lastCheck: null,
  checkNow: () => {}
}));
