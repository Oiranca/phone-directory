const ABSOLUTE_PATH = /^(\/|[A-Za-z]:[\\/]|\\\\)/u;

export const ABSOLUTE_PATH_ERROR = "Indica una ruta absoluta.";
export const JSON_EXTENSION_ERROR = "El archivo debe terminar en .json.";
export const BACKUP_FOLDER_ERROR = "El archivo no puede estar dentro de la carpeta de copias de seguridad.";

/** Returns an inline error for a draft update source path, or "" when it is acceptable. */
export const validateUpdateSourcePath = (value: string): string => {
  const path = value.trim();
  if (!path) return "";
  if (!ABSOLUTE_PATH.test(path)) return ABSOLUTE_PATH_ERROR;
  if (!path.toLowerCase().endsWith(".json")) return JSON_EXTENSION_ERROR;
  return "";
};

// Tauri rejects invoke() with a plain string, not an Error.
const rejectionText = (error: unknown): string =>
  typeof error === "string" ? error : error instanceof Error ? error.message : "";

/** Maps a backend rejection of the update source path to Spanish, or "" when it is about something else. */
export const updateSourceRejection = (error: unknown): string => {
  const text = rejectionText(error);
  if (text.includes("update source path must be absolute")) return ABSOLUTE_PATH_ERROR;
  if (text.includes("update source path must end in .json")) return JSON_EXTENSION_ERROR;
  if (text.includes("update source path cannot be inside the backup directory")) return BACKUP_FOLDER_ERROR;
  return "";
};
