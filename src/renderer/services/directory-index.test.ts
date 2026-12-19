import { describe, expect, it } from "vitest";
import { DIRECTORY_INDEX_ITEMS } from "./directory-index";
import type { ContactRecord } from "../../shared/types/contact";
import { searchRecords } from "./search.service";
import type { DirectoryFilters } from "./search.service";
// The header navigation's labels are the navigation's single source; importing them keeps this guard in step with it.
import { NAV_LABELS } from "../components/layout/TopNav";

const FILTERS: DirectoryFilters = { selectedType: "all", selectedArea: "all", selectedTags: [], showInactive: true };

const fold = (value: string) => value.normalize("NFD").replace(/\p{M}/gu, "").trim().toLocaleLowerCase("es");

describe("DIRECTORY_INDEX_ITEMS", () => {
  it("lists the owner's index options alphabetically", () => {
    expect(DIRECTORY_INDEX_ITEMS.map((item) => item.label)).toEqual([
      "Admisión central", "Almacenes", "Atención al usuario", "Citas", "Consultas externas planta 5",
      "Corporativos", "Direcciones y subdirecciones", "Emergencias", "Geriatría", "Hospitales de día",
      "Laboratorios", "Plantas Hospitalización", "Quirófanos", "Rayos", "Rehabilitación", "Secretarías",
      "Sindicatos", "Supervisores", "Telecomunicaciones", "Trabajadoras sociales", "UMI", "Urgencias"
    ]);
  });

  it("has no duplicate labels or queries", () => {
    const labels = DIRECTORY_INDEX_ITEMS.map((item) => fold(item.label));
    const queries = DIRECTORY_INDEX_ITEMS.map((item) => fold(item.query));

    expect(new Set(labels).size).toBe(labels.length);
    expect(new Set(queries).size).toBe(queries.length);
  });

  it("gives every item a unique URL-safe slug", () => {
    const slugs = DIRECTORY_INDEX_ITEMS.map((item) => item.slug);

    expect(new Set(slugs).size).toBe(slugs.length);
    for (const slug of slugs) expect(slug).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
    expect(DIRECTORY_INDEX_ITEMS.find((item) => item.label === "Secretarías")?.slug).toBe("secretarias");
  });

  it("never reuses a label the header navigation already shows", () => {
    const navLabels = new Set(NAV_LABELS.map(fold));

    for (const item of DIRECTORY_INDEX_ITEMS) {
      expect(navLabels.has(fold(item.label)), item.label).toBe(false);
    }
  });
});

// Department each importer gives a contact of that sheet: the named service
// sheets in SERVICE_SHEETS (spreadsheet-import.service.ts, spreadsheet_import/profile.rs),
// otherwise the sheet's own name. Only the capitalisation of the named ones differs from the label.
const IMPORTED_DEPARTMENT: Record<string, string> = {
  "Admisión central": "Admisión Central",
  Rayos: "Rayos",
  Secretarías: "Secretarías",
  Urgencias: "Urgencias",
  "Hospitales de día": "Hospitales de día",
  UMI: "UMI",
  Supervisores: "Supervisores-as"
};

const recordInDepartment = (id: string, department: string): ContactRecord => ({
  id,
  externalId: id,
  type: "service",
  displayName: "Contacto",
  organization: { department },
  contactMethods: { phones: [], emails: [], socials: [] },
  beepers: [],
  aliases: [],
  tags: [],
  status: "active",
  source: { externalId: id, sheetSlug: "test", sheetRow: "1" },
  audit: { createdAt: "2026-01-01T00:00:00Z", updatedAt: "2026-01-01T00:00:00Z", createdBy: "test", updatedBy: "test" }
});

describe("DIRECTORY_INDEX_ITEMS queries", () => {
  it.each(DIRECTORY_INDEX_ITEMS.map((item) => [item.label, item] as const))(
    "%s finds a contact carrying the department its importer produces",
    (label, item) => {
      const imported = recordInDepartment("imported", IMPORTED_DEPARTMENT[label] ?? label);
      const unrelated = recordInDepartment("unrelated", "Zzz departamento ajeno");

      const found = searchRecords([unrelated, imported], item.query, FILTERS).map((record) => record.id);

      expect(found).toContain("imported");
      expect(found).not.toContain("unrelated");
    }
  );
});
