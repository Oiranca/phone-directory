import { describe, expect, it } from "vitest";
import { BACKEND_REASONS } from "./backendReasons";
import { toCompactToastMessage, toFailureToast } from "./toastMessage";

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
    it("puts the caller's failure sentence before a reason that does not say what failed", () => {
      expect(toCompactToastMessage("El archivo no es un JSON válido. Elige otro archivo.", "No se pudo importar el archivo.")).toBe(
        "No se pudo importar el archivo. El archivo no es un JSON válido. Elige otro archivo."
      );
    });

    it("shows a self-contained reason alone", () => {
      expect(toCompactToastMessage("No se pudo crear el busca. Inténtalo de nuevo; si vuelve a pasar, avisa a informática.", "Error al crear el busca.")).toBe(
        "No se pudo crear el busca. Inténtalo de nuevo; si vuelve a pasar, avisa a informática."
      );
    });

    it("ignores surrounding whitespace when matching a known reason", () => {
      expect(toCompactToastMessage("  Otra operación está guardando contactos. Inténtalo de nuevo.\n", "fallback.")).toBe(
        "Otra operación está guardando contactos. Inténtalo de nuevo."
      );
    });

    it("shows a reason that names a value the backend filled in", () => {
      expect(toCompactToastMessage('El número de equipo "12" ya está registrado. Usa otro número.', "No se pudo guardar el equipo.")).toBe(
        'No se pudo guardar el equipo. El número de equipo "12" ya está registrado. Usa otro número.'
      );
    });

    it.each([
      "invalid data in contacts.json: file is too large",
      "beepers JSON is too large",
      "verify path failed for contacts.json",
      "operación: leer archivo; tipo de error: NotFound; código del sistema: 2",
      "plain string",
      "",
      'El número de equipo "12" ya está registrado.',
      'El número de equipo "a\nb" ya está registrado. Usa otro número.',
      "Otra operación está guardando contactos. Inténtalo de nuevo. Ruta afectada: /Users/foo/data"
    ])("falls back for an unknown or English reason: %j", (reason) => {
      expect(toCompactToastMessage(reason, "fallback")).toBe("fallback");
    });

    it.each(BACKEND_REASONS.filter((reason) => !reason.pattern))("shows the known reason: $template", ({ template, selfContained }) => {
      expect(toCompactToastMessage(template, "Fallo.")).toBe(selfContained ? template : `Fallo. ${template}`);
    });
  });
});

describe("toFailureToast", () => {
  it("is an error for a rejection that changed nothing", () => {
    expect(toFailureToast("El archivo no es un JSON válido. Elige otro archivo.", "Fallo.").type).toBe("error");
    expect(toFailureToast(new Error("x"), "Fallo.").type).toBe("error");
  });

  it("is a warning when the change was applied although the command failed", () => {
    expect(
      toFailureToast("La importación se aplicó, pero no se pudo registrar por completo. Revisa el resultado en Contactos.", "Fallo.")
    ).toEqual({
      type: "warning",
      message: "La importación se aplicó, pero no se pudo registrar por completo. Revisa el resultado en Contactos."
    });
  });
});
