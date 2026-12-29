import { describe, expect, it } from "vitest";
import { DIRECTORY_INDEX_ITEMS, isInServiceDepartments } from "./directory-index";
import type { ContactRecord } from "../../shared/types/contact";
import { normalizeSearchQuery } from "./search.service";
// The header navigation's labels are the navigation's single source; importing them keeps this guard in step with it.
import { NAV_LABELS } from "../components/layout/TopNav";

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

  it("has no duplicate labels", () => {
    const labels = DIRECTORY_INDEX_ITEMS.map((item) => fold(item.label));

    expect(new Set(labels).size).toBe(labels.length);
  });

  it("never lists the same department under two services", () => {
    const departments = DIRECTORY_INDEX_ITEMS.flatMap((item) => item.departments.map(normalizeSearchQuery));

    expect(new Set(departments).size).toBe(departments.length);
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

// Departments the importer gives the contacts of the agenda file's tabs: the
// outputs pinned by `tab_names_become_the_departments_the_service_filters_list`
// (profile.rs) and the named service sheets of SERVICE_SHEETS.
const IMPORTED_DEPARTMENTS = [
  "Telefonos Emergencias", "Corporativos", "Plantas Hospitalización", "Trabajadores Sociales", "Quirófanos",
  "Atención Al Usuario", "Adm Citas CCEE Mañana", "Adm Citas CCEE Tarde", "Citas Varios Servicios", "CCEE 5ª",
  "CCEE 5 Bloque Central", "Supervisores Por Planta", "Supervisores Por Servicios", "Direcciones Y Subdirecciones",
  "Rehabilitación", "Laboratorios", "Almacenes", "Sindicatos", "Telecomunicaciones", "Admisión Central", "Rayos",
  "Secretarías", "Urgencias", "Hospitales de día", "UMI",
  // Not services of their own: other zones and the second-floor consultations.
  "CCEE 2 A Izquierda", "CCEE 2 Bloque Central", "Polivalente", "Juan Carlos 1º", "Salud Mental", "Centros de salud"
].map(normalizeSearchQuery);

// Spellings older imports stored, which the filters must keep matching.
const LEGACY_DEPARTMENT_SPELLINGS = ["QuiróFanos", "Umi", "RehabilitacióN", "AtencióN Al Usuario", "Adm Citas Ccee MañAna", "Supervisores-as"];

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

describe("DIRECTORY_INDEX_ITEMS departments", () => {
  it("maps every service to a department the importer produces, except Geriatría, which has no tab", () => {
    const withoutTab = DIRECTORY_INDEX_ITEMS
      .filter((item) => !item.departments.some((department) => IMPORTED_DEPARTMENTS.includes(normalizeSearchQuery(department))))
      .map((item) => item.label);

    expect(withoutTab).toEqual(["Geriatría"]);
  });

  it("lists a contact under its service whatever the case or accents of the stored department", () => {
    const quirofanos = DIRECTORY_INDEX_ITEMS.find((item) => item.label === "Quirófanos")!;

    expect(isInServiceDepartments(recordInDepartment("a", "QuiróFanos"), quirofanos)).toBe(true);
    expect(isInServiceDepartments(recordInDepartment("b", "  quirofanos "), quirofanos)).toBe(true);
  });

  it("keeps a contact of the Quirófanos tab out of Admisión central and Emergencias", () => {
    const quirofanos = recordInDepartment("q", "Quirófanos");
    const byLabel = (label: string) => DIRECTORY_INDEX_ITEMS.find((item) => item.label === label)!;

    expect(isInServiceDepartments(quirofanos, byLabel("Admisión central"))).toBe(false);
    expect(isInServiceDepartments(quirofanos, byLabel("Emergencias"))).toBe(false);
    expect(isInServiceDepartments(recordInDepartment("e", "Telefonos Emergencias"), byLabel("Emergencias"))).toBe(true);
  });

  // The canonical title-case writing the import gives a department (`canonical_department`):
  // connectors in lowercase, short acronyms in capitals.
  it("lists a contact under the same service when its department is written canonical", () => {
    const canonicalWritings: Array<[string, string]> = [
      ["Direcciones y Subdirecciones", "Direcciones y subdirecciones"],
      ["Atención al Usuario", "Atención al usuario"],
      ["Supervisores por Planta", "Supervisores"],
      ["Supervisores por Servicios", "Supervisores"],
      ["Supervisores-As", "Supervisores"],
      ["Adm Citas CCEE Mañana", "Citas"],
      ["CCEE 5ª", "Consultas externas planta 5"],
      ["Hospitales de Día", "Hospitales de día"],
      ["Quirófanos", "Quirófanos"],
      ["UMI", "UMI"]
    ];

    for (const [department, label] of canonicalWritings) {
      const listed = DIRECTORY_INDEX_ITEMS.filter((item) => isInServiceDepartments(recordInDepartment("c", department), item)).map((item) => item.label);

      expect(listed, department).toEqual([label]);
    }
  });

  it("keeps matching the spellings older imports stored", () => {
    const listed = (department: string) =>
      DIRECTORY_INDEX_ITEMS.filter((item) => isInServiceDepartments(recordInDepartment("l", department), item)).map((item) => item.label);

    for (const department of LEGACY_DEPARTMENT_SPELLINGS) expect(listed(department), department).toHaveLength(1);
  });

  it("lists every supervisors' tab under Supervisores", () => {
    const supervisores = DIRECTORY_INDEX_ITEMS.find((item) => item.label === "Supervisores")!;

    for (const department of ["Supervisores Por Planta", "Supervisores Por Servicios", "Supervisores-as"]) {
      expect(isInServiceDepartments(recordInDepartment("s", department), supervisores), department).toBe(true);
    }
  });

  describe("a record with no department", () => {
    const byLabel = (label: string) => DIRECTORY_INDEX_ITEMS.find((item) => item.label === label)!;
    const withService = (service: string | undefined, department?: string) => ({
      ...recordInDepartment("n", "x"),
      organization: { ...(service === undefined ? {} : { service }), ...(department === undefined ? {} : { department }) }
    });

    it("is listed by its service name, ignoring case and accents", () => {
      expect(isInServiceDepartments(withService("QUIRÓFANOS"), byLabel("Quirófanos"))).toBe(true);
      expect(isInServiceDepartments(withService("  hospitales de dia "), byLabel("Hospitales de día"))).toBe(true);
    });

    it("is never listed under another service, so a Quirófanos record stays out of Admisión central", () => {
      expect(isInServiceDepartments(withService("QUIRÓFANOS"), byLabel("Admisión central"))).toBe(false);
      expect(isInServiceDepartments(withService("QUIRÓFANOS"), byLabel("Emergencias"))).toBe(false);
    });

    it("needs the whole service name, not part of it", () => {
      expect(isInServiceDepartments(withService("Quirófanos de urgencias"), byLabel("Quirófanos"))).toBe(false);
      expect(isInServiceDepartments(withService("Quirófano"), byLabel("Quirófanos"))).toBe(false);
    });

    it("lets a department outrank the service", () => {
      expect(isInServiceDepartments(withService("QUIRÓFANOS", "Urgencias"), byLabel("Quirófanos"))).toBe(false);
      expect(isInServiceDepartments(withService("QUIRÓFANOS", "Urgencias"), byLabel("Urgencias"))).toBe(true);
    });

    it("lists Geriatría by its service name although it has no tab", () => {
      expect(isInServiceDepartments(withService("GERIATRÍA"), byLabel("Geriatría"))).toBe(true);
    });

    it("lists an older spelling of the service by its alias, and only whole and without a department", () => {
      expect(isInServiceDepartments(withService("HOSPITAL DE DÍA"), byLabel("Hospitales de día"))).toBe(true);
      expect(isInServiceDepartments(withService("RADIODIAGNÓSTICO"), byLabel("Rayos"))).toBe(true);
      expect(isInServiceDepartments(withService("Radiodiagnóstico infantil"), byLabel("Rayos"))).toBe(false);
      expect(isInServiceDepartments(withService("RADIODIAGNÓSTICO", "Urgencias"), byLabel("Rayos"))).toBe(false);
      expect(isInServiceDepartments(withService("RADIODIAGNÓSTICO"), byLabel("Urgencias"))).toBe(false);
      expect(isInServiceDepartments(withService(undefined, "Radiodiagnóstico"), byLabel("Rayos"))).toBe(false);
    });

    it("matches nothing without a service either", () => {
      expect(DIRECTORY_INDEX_ITEMS.some((item) => isInServiceDepartments(withService(undefined), item))).toBe(false);
      expect(DIRECTORY_INDEX_ITEMS.some((item) => isInServiceDepartments(withService("  "), item))).toBe(false);
    });
  });
});
