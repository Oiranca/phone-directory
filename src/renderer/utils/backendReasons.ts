/**
 * The Spanish messages the Rust backend rejects with that are written for the person using the
 * app. Any other rejection can be English or technical and never reaches the screen; it gets the
 * caller's Spanish fallback. A reason the backend rewords falls back until it is updated here:
 * backendReasons.test.ts fails when an entry is no longer in the Rust source.
 */
export const KNOWN_BACKEND_REASONS: readonly string[] = [
  // Busca (beepers)
  "No se encontró el busca solicitado.",
  "No se encontró el busca importado solicitado.",
  "El titular del busca es obligatorio.",
  "No se encontró el equipo solicitado.",
  "Los miembros del equipo no son válidos.",
  "No se pudo generar un ID único para el busca después de 1000 intentos.",
  // Merging contacts with the same name
  "Los contactos han cambiado desde la vista previa. Vuelve a preparar la unión.",
  "Los contactos guardados no tienen un formato válido.",
  "No se pudieron leer los contactos guardados. No se ha cambiado nada.",
  "No se pudo crear la copia de seguridad. No se ha cambiado nada.",
  "No se pudieron guardar los contactos. La copia de seguridad se hizo justo antes.",
  "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada.",
  "Otra operación está guardando contactos. Inténtalo de nuevo.",
  // Importing a JSON, CSV or spreadsheet file
  "No se pudo acceder al archivo seleccionado.",
  "El archivo seleccionado cambió después de la vista previa. Vuelve a seleccionarlo.",
  "El archivo no es un JSON válido.",
  "El archivo JSON contiene demasiados campos para procesarlo de forma segura.",
  "El archivo JSON no es un archivo combinado, una agenda, un archivo de buscas ni una configuración válida de HospiAgenda.",
  "La importación JSON ya no es válida. Vuelve a seleccionar el archivo.",
  "La importación ya no es válida. Vuelve a seleccionar el archivo.",
  "El archivo no contiene filas válidas para importar.",
  "La importación se aplicó, pero no se pudo registrar por completo. Recarga los datos para ver el resultado.",
  "No se pudieron guardar los buscas importados.",
  "No se pudo importar el archivo combinado ni restaurar los buscas anteriores. Revisa los buscas y restaura la última copia de seguridad.",
  "Las políticas de conflicto no tienen un formato válido.",
  "Hay políticas de conflicto para filas que ya no tienen conflicto. Vuelve a preparar la importación.",
  // Directory updates and export
  "El archivo publicado no contiene un directorio y no se puede aplicar.",
  "El archivo publicado cambió mientras se preparaba la actualización. Vuelve a intentarlo.",
  "No hay ninguna actualización del directorio pendiente.",
  "No se pudo leer el archivo de actualizaciones. Comprueba la carpeta compartida y vuelve a intentarlo.",
  "Elige una ubicación fuera de los datos de HospiAgenda para exportar."
];

export const isKnownBackendReason = (reason: string) => KNOWN_BACKEND_REASONS.includes(reason);
