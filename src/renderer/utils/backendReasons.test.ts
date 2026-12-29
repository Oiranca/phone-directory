import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { BACKEND_REASONS, findBackendReason, findTechnicalDetail, HOLDER_REQUIRED_REASON, TECHNICAL_DETAIL_TEMPLATES } from "./backendReasons";

const rustDirectory = join(process.cwd(), "src-tauri", "src");
// Test modules sit at the end of each file; a reason only a test says is not one the backend says.
const rustSource = readdirSync(rustDirectory)
  .filter((name) => name.endsWith(".rs"))
  .map((name) => readFileSync(join(rustDirectory, name), "utf8"))
  .map((source) => source.split("#[cfg(test)]")[0])
  .join("\n");

describe("BACKEND_REASONS", () => {
  it.each(BACKEND_REASONS)("is still said by the backend: $template", ({ template }) => {
    expect(rustSource).toContain(`"${template.replaceAll('"', '\\"')}"`);
  });

  it("lists every reason once", () => {
    const templates = BACKEND_REASONS.map((reason) => reason.template);
    expect(new Set(templates).size).toBe(templates.length);
  });

  it("gives every template with a placeholder a pattern, and no other", () => {
    for (const { template, pattern } of BACKEND_REASONS) {
      expect(Boolean(pattern)).toBe(template.includes("{"));
    }
  });

  it("lists the holder reason the busca form shows under its field", () => {
    expect(BACKEND_REASONS.some((reason) => reason.template === HOLDER_REQUIRED_REASON)).toBe(true);
  });
});

describe("findBackendReason", () => {
  it("is empty for anything that is not a known string", () => {
    expect(findBackendReason(new Error(HOLDER_REQUIRED_REASON))).toBeNull();
    expect(findBackendReason(undefined)).toBeNull();
    expect(findBackendReason("contacts metadata is invalid")).toBeNull();
  });

  it("marks a stale preview as not worth retrying and an ordinary reason as retryable", () => {
    expect(findBackendReason("La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.")?.reason.retryable).toBe(false);
    expect(findBackendReason("Otra operación está guardando contactos. Inténtalo de nuevo.")?.reason.retryable).not.toBe(false);
  });

  it("marks an empty file as not worth retrying", () => {
    expect(findBackendReason("El archivo no contiene filas válidas para importar. Elige otro archivo.")?.reason.retryable).toBe(false);
  });

  it("ties the duplicate team number to its field", () => {
    expect(findBackendReason('El número de equipo "9001" ya está registrado. Usa otro número.')?.reason.field).toBe("teamDisplayId");
    expect(findBackendReason('El número de busca "B-1" ya está registrado. Usa otro número.')?.reason.field).toBeUndefined();
  });

  it("marks both conflict reasons as not worth retrying", () => {
    expect(findBackendReason("Los conflictos no tienen un formato válido. Vuelve a seleccionar el archivo.")?.reason.retryable).toBe(false);
    expect(
      findBackendReason("Hay decisiones de conflicto para filas que ya no tienen conflicto. Vuelve a seleccionar el archivo.")?.reason.retryable
    ).toBe(false);
  });
});

describe("findTechnicalDetail", () => {
  it.each(TECHNICAL_DETAIL_TEMPLATES)("is still said by the backend: %s", (template) => {
    expect(rustSource).toContain(`"${template}"`);
  });

  it.each([
    "operación: listar copias de seguridad; tipo de error: permiso denegado; código del sistema: 5",
    "operación: leer archivo; tipo de error: otro",
    "no se pudo resolver la carpeta de datos"
  ])("passes the sanitised diagnostic through: %s", (detail) => {
    expect(findTechnicalDetail(` ${detail} `)).toBe(detail);
  });

  it.each([
    "invalid data in contacts.json: file is too large",
    "operación: leer archivo; tipo de error: otro; código del sistema: 5; ruta: /Users/foo",
    "operación: leer /Users/foo/contacts.json; tipo de error: otro",
    "broken refresh",
    "operación: leer archivo; tipo de error: otro (Other)",
    "operación: leer archivo; tipo de error: PermissionDenied",
    ""
  ])("hides anything else: %j", (detail) => {
    expect(findTechnicalDetail(detail)).toBeNull();
  });

  it("hides an Error and a non-string", () => {
    expect(findTechnicalDetail(new Error("no se pudo resolver la carpeta de datos"))).toBeNull();
    expect(findTechnicalDetail(undefined)).toBeNull();
  });
});
