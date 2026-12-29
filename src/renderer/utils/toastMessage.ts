import { findBackendReason } from "./backendReasons";

const DIAGNOSTIC_SUFFIX_PATTERNS = [
  /\s+Ruta afectada:.*$/u,
  /\s+Ruta de origen:.*$/u,
  /\s+Ruta de destino:.*$/u,
  /\s+Archivo afectado:.*$/u
];

// Tauri rejects invoke() with a plain string. Only a known Spanish backend reason is shown (any
// other string can be English or technical), after the caller's failure sentence, which must end
// in a full stop, unless the reason already says what failed or happened.
export const toCompactToastMessage = (error: unknown, fallback: string) => {
  const known = findBackendReason(error);
  if (known) return known.reason.selfContained ? known.text : `${fallback} ${known.text}`;
  if (typeof error === "string") return fallback;

  if (!(error instanceof Error)) {
    return fallback;
  }

  const sanitized = DIAGNOSTIC_SUFFIX_PATTERNS.reduce(
    (message, pattern) => message.replace(pattern, ""),
    error.message
  ).trim();

  return sanitized || fallback;
};

/** A failure toast; a warning when the change was applied although the command rejected. */
export const toFailureToast = (error: unknown, fallback: string) => ({
  type: findBackendReason(error)?.reason.applied ? ("warning" as const) : ("error" as const),
  message: toCompactToastMessage(error, fallback)
});

// Tauri rejects invoke() and listen() with a plain string, not an Error.
export const rejectionText = (error: unknown): string => {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "";
};
