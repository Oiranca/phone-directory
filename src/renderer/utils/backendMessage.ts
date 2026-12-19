/**
 * The backend's user-facing refusals are capitalised Spanish sentences; its
 * internal errors are lowercase English. Tauri rejects invoke() with a plain
 * string, so only the former is safe to show.
 */
export const userFacingMessage = (error: unknown, fallback: string): string => {
  const text = typeof error === "string" ? error.trim() : "";
  return /^\p{Lu}/u.test(text) ? text : fallback;
};
