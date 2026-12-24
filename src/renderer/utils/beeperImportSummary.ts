import type { CsvImportPreview } from "../../shared/types/contact";

type BeeperImportCounts = Pick<CsvImportPreview, "parsedBeepersCellCount" | "incomingBeeperRecordCount" | "currentBeeperRecordCount">;

const count = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;

/**
 * Text for the preview panel and the confirmation dialog. Leads with what is
 * filled in and added, then explains how many pager numbers in the file were
 * repeated (the import keys on the pager number), then that imported buscas
 * absent from the file are kept. Manually created buscas are never touched by
 * the import.
 */
export const describeBeeperImport = (counts: BeeperImportCounts): string => {
  const incoming = counts.incomingBeeperRecordCount;
  const current = counts.currentBeeperRecordCount;
  const repeated = counts.parsedBeepersCellCount - incoming;
  const fromFile = count(incoming, "busca", "buscas");

  const update = `Se completarán los datos que falten en los buscas guardados que estén en el archivo y se añadirán los nuevos; el archivo tiene ${fromFile}.`;
  const lead =
    current === 0
      ? `No hay buscas guardados; ${incoming === 1 ? "se importará" : "se importarán"} ${fromFile} del archivo.`
      : current == null
        ? `Los buscas guardados no se pueden leer; los buscas del archivo (${incoming}) podrían no guardarse.`
        : update;

  // Nothing can be said about the stored buscas when they cannot be read.
  if (current == null) {
    return lead;
  }

  const sentences = [lead];
  if (repeated > 0) {
    sentences.push(
      `El archivo tenía ${count(counts.parsedBeepersCellCount, "número de busca", "números de busca")}; ` +
      `${repeated} ${repeated === 1 ? "estaba repetido y se guardará" : "estaban repetidos y se guardarán"} una sola vez.`
    );
  }
  if (current !== 0) {
    sentences.push("Los buscas importados anteriormente que no estén en el archivo se conservarán.");
  }
  return sentences.join(" ");
};
