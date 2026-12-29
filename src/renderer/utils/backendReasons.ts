/**
 * The Spanish messages the Rust backend rejects with that are written for the person using the
 * app. Any other rejection can be English or technical and never reaches the screen; it gets the
 * caller's Spanish fallback. A reason the backend rewords falls back until it is updated here:
 * backendReasons.test.ts fails when an entry is no longer in the non-test Rust source. It cannot
 * tell a rejection from a message the backend returns successfully, so only add a reason that a
 * command rejects with.
 */
export interface BackendReason {
  /** The Rust literal. "{name}" marks a value the backend fills in. */
  template: string;
  /** Required exactly when the template has a placeholder. */
  pattern?: RegExp;
  /** It already says what failed or what happened, so the caller's failure sentence is not put before it. */
  selfContained?: true;
  /** Asking again cannot work. */
  retryable?: false;
  /** The change was applied although the command rejected. */
  applied?: true;
}

export const HOLDER_REQUIRED_REASON = "El titular del busca es obligatorio. Escribe quién lo tiene asignado.";

export const BACKEND_REASONS: readonly BackendReason[] = [
  // Busca (beepers)
  { template: "No se encontró el busca. Vuelve a la lista y comprueba que sigue ahí.", selfContained: true },
  { template: "No se encontró el busca importado. Vuelve a la lista y comprueba que sigue ahí.", selfContained: true },
  { template: HOLDER_REQUIRED_REASON },
  { template: "No se encontró el equipo. Vuelve a la lista y comprueba que sigue ahí.", selfContained: true },
  { template: "Los miembros del equipo no son válidos. Revisa los buscas elegidos e inténtalo de nuevo." },
  { template: "No se pudo crear el busca. Inténtalo de nuevo; si vuelve a pasar, avisa a informática.", selfContained: true },
  {
    template: 'El número de busca "{number}" ya está registrado. Usa otro número.',
    pattern: /^El número de busca "[^"\n]{1,255}" ya está registrado\. Usa otro número\.$/u
  },
  {
    template: 'El número de equipo "{display_id}" ya está registrado. Usa otro número.',
    pattern: /^El número de equipo "[^"\n]{1,255}" ya está registrado\. Usa otro número\.$/u
  },
  // Merging contacts with the same name
  { template: "Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.", selfContained: true },
  {
    template: "Los contactos guardados no tienen un formato válido. No se ha cambiado nada; restaura una copia de seguridad en Configuración.",
    selfContained: true
  },
  { template: "No se pudieron leer los contactos guardados. No se ha cambiado nada.", selfContained: true },
  { template: "No se pudo crear la copia de seguridad. No se ha cambiado nada.", selfContained: true },
  {
    template: "No se pudieron guardar los contactos. Antes se hizo una copia de seguridad; puedes restaurarla en Configuración.",
    selfContained: true
  },
  { template: "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada.", selfContained: true },
  { template: "Otra operación está guardando contactos. Inténtalo de nuevo.", selfContained: true },
  // Importing a JSON, CSV or spreadsheet file
  {
    template: "No se pudo acceder al archivo seleccionado. Elige el archivo de nuevo y comprueba que no esté abierto en otro programa.",
    selfContained: true
  },
  { template: "El archivo seleccionado cambió después de la vista previa. Vuelve a seleccionar el archivo.", selfContained: true },
  { template: "El archivo no es un JSON válido. Elige otro archivo." },
  { template: "El archivo JSON contiene demasiados campos para procesarlo de forma segura. Elige otro archivo." },
  { template: "El archivo JSON no contiene contactos, buscas ni configuración de HospiAgenda. Elige otro archivo." },
  { template: "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.", selfContained: true, retryable: false },
  { template: "El archivo no contiene filas válidas para importar. Elige otro archivo." },
  {
    template: "La importación se aplicó, pero no se pudo registrar por completo. Revisa el resultado en Contactos.",
    selfContained: true,
    applied: true
  },
  {
    template: "No se pudo importar el archivo y los buscas pueden haber quedado incompletos. Restaura la última copia de seguridad en Configuración.",
    selfContained: true
  },
  { template: "Los conflictos no tienen un formato válido. Vuelve a seleccionar el archivo.", retryable: false },
  {
    template: "Hay decisiones de conflicto para filas que ya no tienen conflicto. Vuelve a seleccionar el archivo.",
    retryable: false
  },
  // Directory updates and export
  { template: "El archivo publicado no contiene un directorio y no se puede aplicar. No se ha cambiado nada.", selfContained: true },
  { template: "El archivo publicado cambió mientras se preparaba la actualización. Inténtalo de nuevo.", selfContained: true },
  { template: "No hay ninguna actualización del directorio pendiente. No se ha cambiado nada.", selfContained: true },
  {
    template: "No se pudo leer el archivo de actualizaciones. Comprueba la carpeta compartida e inténtalo de nuevo.",
    selfContained: true
  },
  { template: "Elige una ubicación fuera de los datos de HospiAgenda para exportar." }
];

/** The known reason a string rejection says, with its trimmed text; null for anything else. */
export const findBackendReason = (error: unknown): { text: string; reason: BackendReason } | null => {
  if (typeof error !== "string") return null;
  const text = error.trim();
  const reason = BACKEND_REASONS.find((candidate) => (candidate.pattern ? candidate.pattern.test(text) : candidate.template === text));
  return reason ? { text, reason } : null;
};

/** The Rust formats of the diagnostic the backend gives for a failed file access. */
export const TECHNICAL_DETAIL_TEMPLATES: readonly string[] = [
  "operación: {operation}; tipo de error: {kind}; código del sistema: {code}",
  "operación: {operation}; tipo de error: {kind}",
  "no se pudo resolver la carpeta de datos"
];

// The operation and the error kind come from fixed Spanish lists with the Rust kind in brackets, and
// the code is a number, so the detail carries no file or folder name.
const TECHNICAL_DETAIL = /^operación: [\p{Ll} ]{1,60}; tipo de error: [\p{Ll} ]{1,60} \([A-Za-z]{1,40}\)(; código del sistema: \d{1,10})?$/u;
const DATA_FOLDER_UNRESOLVED = "no se pudo resolver la carpeta de datos";

/** The trimmed diagnostic of a string rejection when it has the sanitised shape; null for anything else. */
export const findTechnicalDetail = (error: unknown): string | null => {
  if (typeof error !== "string") return null;
  const text = error.trim();
  return TECHNICAL_DETAIL.test(text) || text === DATA_FOLDER_UNRESOLVED ? text : null;
};
