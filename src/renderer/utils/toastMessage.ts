import { isKnownBackendReason } from "./backendReasons";

const DIAGNOSTIC_SUFFIX_PATTERNS = [
  /\s+Ruta afectada:.*$/u,
  /\s+Ruta de origen:.*$/u,
  /\s+Ruta de destino:.*$/u,
  /\s+Archivo afectado:.*$/u
];

// Tauri rejects invoke() with a plain string. Only a known Spanish backend reason is shown:
// any other string can be English or technical.
export const toCompactToastMessage = (error: unknown, fallback: string) => {
  if (typeof error === "string") {
    const reason = error.trim();
    return isKnownBackendReason(reason) ? reason : fallback;
  }

  if (!(error instanceof Error)) {
    return fallback;
  }

  const sanitized = DIAGNOSTIC_SUFFIX_PATTERNS.reduce(
    (message, pattern) => message.replace(pattern, ""),
    error.message
  ).trim();

  return sanitized || fallback;
};

// Tauri rejects invoke() and listen() with a plain string, not an Error.
export const rejectionText = (error: unknown): string => {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "";
};
