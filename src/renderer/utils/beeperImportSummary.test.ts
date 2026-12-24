import { describe, expect, it } from "vitest";
import { describeBeeperImport } from "./beeperImportSummary";

const KEPT = "Los buscas importados anteriormente que no estén en el archivo se conservarán.";
const lead = (fromFile: string) => `Se completarán los datos que falten en los buscas guardados que estén en el archivo y se añadirán los nuevos; el archivo tiene ${fromFile}.`;

describe("describeBeeperImport", () => {
  it("says what is filled in, what is added and what is kept, and explains repeated pager numbers separately", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 231, incomingBeeperRecordCount: 130, currentBeeperRecordCount: 623 }))
      .toBe(`${lead("130 buscas")} El archivo tenía 231 números de busca; 101 estaban repetidos y se guardarán una sola vez. ${KEPT}`);
  });

  it("omits the repeated sentence when no number repeats", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 130, incomingBeeperRecordCount: 130, currentBeeperRecordCount: 623 }))
      .toBe(`${lead("130 buscas")} ${KEPT}`);
  });

  it("uses the singular for one incoming busca", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 1, incomingBeeperRecordCount: 1, currentBeeperRecordCount: 1 }))
      .toBe(`${lead("1 busca")} ${KEPT}`);
  });

  it("uses the singular verb when exactly one number repeats", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 3, incomingBeeperRecordCount: 2, currentBeeperRecordCount: 5 }))
      .toBe(`${lead("2 buscas")} El archivo tenía 3 números de busca; 1 estaba repetido y se guardará una sola vez. ${KEPT}`);
  });

  it("never says stored buscas are replaced or deleted", () => {
    const text = describeBeeperImport({ parsedBeepersCellCount: 4, incomingBeeperRecordCount: 4, currentBeeperRecordCount: 9 });

    expect(text).not.toMatch(/reemplaz|elimin/i);
  });

  it("does not mention updating or keeping when nothing is stored", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 5, incomingBeeperRecordCount: 4, currentBeeperRecordCount: 0 }))
      .toBe("No hay buscas guardados; se importarán 4 buscas del archivo. El archivo tenía 5 números de busca; 1 estaba repetido y se guardará una sola vez.");
  });

  it("uses the singular import verb when nothing is stored and one busca arrives", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 1, incomingBeeperRecordCount: 1, currentBeeperRecordCount: 0 }))
      .toBe("No hay buscas guardados; se importará 1 busca del archivo.");
  });

  it("says the stored buscas cannot be read and promises no completion when their count is unavailable", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 2, incomingBeeperRecordCount: 2, currentBeeperRecordCount: null }))
      .toBe(`Los buscas guardados no se pueden leer; los 2 buscas del archivo podrían no guardarse.`);
  });
  it("uses the singular for one busca when the stored ones cannot be read", () => {
    expect(describeBeeperImport({ parsedBeepersCellCount: 1, incomingBeeperRecordCount: 1, currentBeeperRecordCount: null }))
      .toBe("Los buscas guardados no se pueden leer; el busca del archivo podría no guardarse.");
  });
});
