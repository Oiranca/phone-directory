import { describe, expect, it } from "vitest";
import { KNOWN_BACKEND_REASONS } from "./backendReasons";
import { toCompactToastMessage } from "./toastMessage";

describe("toCompactToastMessage", () => {
  it("returns the fallback when the input is neither an Error nor a string", () => {
    expect(toCompactToastMessage(undefined, "fallback message")).toBe("fallback message");
    expect(toCompactToastMessage(null, "fallback message")).toBe("fallback message");
    expect(toCompactToastMessage({ message: "not an Error" }, "fallback message")).toBe(
      "fallback message"
    );
  });

  it("strips a 'Ruta afectada:' diagnostic suffix", () => {
    const error = new Error("No se pudo escribir el archivo Ruta afectada: /Users/foo/data/contacts.json");

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo escribir el archivo");
  });

  it("strips a 'Ruta de origen:' diagnostic suffix", () => {
    const error = new Error("No se pudo copiar el archivo Ruta de origen: /Users/foo/source.json");

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo copiar el archivo");
  });

  it("strips a 'Ruta de destino:' diagnostic suffix", () => {
    const error = new Error("No se pudo copiar el archivo Ruta de destino: /Users/foo/dest.json");

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo copiar el archivo");
  });

  it("strips an 'Archivo afectado:' diagnostic suffix", () => {
    const error = new Error("No se pudo procesar el archivo Archivo afectado: contacts.xlsx");

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo procesar el archivo");
  });

  it("strips every diagnostic suffix combined in one message", () => {
    const error = new Error(
      "No se pudo crear la copia de seguridad" +
        " Ruta afectada: /Users/foo/data" +
        " Ruta de origen: /Users/foo/source" +
        " Ruta de destino: /Users/foo/dest" +
        " Archivo afectado: contacts.json"
    );

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo crear la copia de seguridad");
  });

  it("falls back when stripping the diagnostic suffix leaves an empty string", () => {
    const error = new Error(" Ruta afectada: /Users/foo/data/contacts.json");

    expect(toCompactToastMessage(error, "fallback message")).toBe("fallback message");
  });

  it("returns the trimmed message unchanged when there is nothing to strip", () => {
    const error = new Error("No se pudo guardar la configuración.");

    expect(toCompactToastMessage(error, "fallback")).toBe("No se pudo guardar la configuración.");
  });

  describe("when the backend rejects with a plain string", () => {
    it("shows a known Spanish backend reason instead of the fallback", () => {
      expect(toCompactToastMessage("El titular del busca es obligatorio.", "fallback")).toBe(
        "El titular del busca es obligatorio."
      );
    });

    it("ignores surrounding whitespace when matching a known reason", () => {
      expect(toCompactToastMessage("  El titular del busca es obligatorio.\n", "fallback")).toBe(
        "El titular del busca es obligatorio."
      );
    });

    it.each([
      "invalid data in contacts.json: file is too large",
      "beepers JSON is too large",
      "verify path failed for contacts.json",
      "operación: leer archivo; tipo de error: NotFound; código del sistema: 2",
      "plain string",
      ""
    ])("falls back for an unknown or English reason: %j", (reason) => {
      expect(toCompactToastMessage(reason, "fallback")).toBe("fallback");
    });

    it("does not show a known reason with extra text around it", () => {
      expect(toCompactToastMessage("El titular del busca es obligatorio. Ruta afectada: /Users/foo/data", "fallback")).toBe(
        "fallback"
      );
    });

    it.each(KNOWN_BACKEND_REASONS)("shows the known reason as it is: %s", (reason) => {
      expect(toCompactToastMessage(reason, "fallback")).toBe(reason);
    });
  });
});
