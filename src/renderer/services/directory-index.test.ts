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

// Departments the importer gives the contacts of the agenda file's tabs (a tab's
// name, title-cased, without underscores). "Supervisores-as" is the department
// older imports gave the supervisors.
const IMPORTED_DEPARTMENTS = [
  "Telefonos Emergencias", "Corporativos", "Plantas HospitalizacióN", "Urgencias", "Trabajadores Sociales",
  "QuiróFanos", "Admisión Central", "Almacenes", "Rayos", "AtencióN Al Usuario", "Hospitales de día", "Umi",
  "Secretarías", "Sindicatos", "Telecomunicaciones", "Adm Citas Ccee MañAna", "Adm Citas Ccee Tarde",
  "Citas Varios Servicios", "Ccee 2 A Izquierda", "Ccee 2 Bloque Central", "Ccee 5ª", "Ccee 5 Bloque Central",
  "Supervisores Por Planta", "Supervisores Por Servicios", "Supervisores-as", "Direcciones Y Subdirecciones",
  "RehabilitacióN", "Laboratorios", "Polivalente", "Juan Carlos 1º", "Salud Mental", "Centros de salud"
].map(normalizeSearchQuery);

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

    it("matches nothing without a service either", () => {
      expect(DIRECTORY_INDEX_ITEMS.some((item) => isInServiceDepartments(withService(undefined), item))).toBe(false);
      expect(DIRECTORY_INDEX_ITEMS.some((item) => isInServiceDepartments(withService("  "), item))).toBe(false);
    });
  });
});
