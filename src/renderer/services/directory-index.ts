import type { ContactRecord } from "../../shared/types/contact";
import { normalizeSearchQuery } from "./search.service";

export interface DirectoryIndexItem {
  /** Text shown in the Agenda sub-navigation and as the modal title. */
  label: string;
  /** URL-safe id used in the `servicio` search parameter. */
  slug: string;
  /** Departments whose contacts the modal lists, compared normalised (case, accents, spacing). */
  departments: readonly string[];
}

/** URL search parameter that opens a service's modal on the Agenda page. */
export const SERVICE_SEARCH_PARAM = "servicio";

/** Router state on service links that push a history entry, so closing the modal can step back over it. */
export const SERVICE_LINK_STATE = { fromServiceLink: true } as const;

const collator = new Intl.Collator("es", { sensitivity: "base" });

const toSlug = (label: string) =>
  label
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLocaleLowerCase("es")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

const sortByLabel = (entries: Array<Pick<DirectoryIndexItem, "label" | "departments">>): readonly DirectoryIndexItem[] =>
  entries
    .map((entry) => ({ ...entry, slug: toSlug(entry.label) }))
    .sort((a, b) => collator.compare(a.label, b.label));

// One entry per option of the agenda index sheets, alphabetical (Spanish
// collation, accents ignored). Entries with their own navigation section (Juan
// Carlos I, Polivalente, Centros de Salud, Salud Mental, Buscas) are not listed.
//
// The importers tag every contact with the name of its sheet (tab) as
// `department`, title-cased and without underscores, so each item lists the
// departments of the tabs that belong to it, taken from the tab names of the
// agenda file ("Agenda_Telefónica ... ACTUALIZADA.ods"). Matching is exact on
// the normalised department, never free text: a contact whose name or notes
// merely mention a service does not belong to it.
//
// A record with no department (older imports) is listed by its `service` field
// instead, when that equals the service's label or one of its departments.
//
// Where an index option is not a tab name, the mapping is the conservative one:
// "Supervisores" is the supervisors' tabs, "Citas" the appointment tabs, and
// "Emergencias" the emergency-phones tab. "Supervisores-as" is the department
// older imports gave the supervisors. "Geriatría" has no tab in that file, so
// it lists nothing until one exists.
export const DIRECTORY_INDEX_ITEMS: readonly DirectoryIndexItem[] = sortByLabel([
  { label: "Admisión central", departments: ["Admisión Central"] },
  { label: "Almacenes", departments: ["Almacenes"] },
  { label: "Atención al usuario", departments: ["Atención Al Usuario"] },
  { label: "Citas", departments: ["Adm Citas Ccee Mañana", "Adm Citas Ccee Tarde", "Citas Varios Servicios"] },
  { label: "Consultas externas planta 5", departments: ["Ccee 5ª", "Ccee 5 Bloque Central"] },
  { label: "Corporativos", departments: ["Corporativos"] },
  { label: "Direcciones y subdirecciones", departments: ["Direcciones Y Subdirecciones"] },
  { label: "Emergencias", departments: ["Telefonos Emergencias"] },
  { label: "Geriatría", departments: ["Geriatría"] },
  { label: "Hospitales de día", departments: ["Hospitales de día"] },
  { label: "Laboratorios", departments: ["Laboratorios"] },
  { label: "Plantas Hospitalización", departments: ["Plantas Hospitalización"] },
  { label: "Quirófanos", departments: ["Quirófanos"] },
  { label: "Rayos", departments: ["Rayos"] },
  { label: "Rehabilitación", departments: ["Rehabilitación"] },
  { label: "Secretarías", departments: ["Secretarías"] },
  { label: "Sindicatos", departments: ["Sindicatos"] },
  { label: "Supervisores", departments: ["Supervisores Por Planta", "Supervisores Por Servicios", "Supervisores-as"] },
  { label: "Telecomunicaciones", departments: ["Telecomunicaciones"] },
  { label: "Trabajadoras sociales", departments: ["Trabajadores Sociales"] },
  { label: "UMI", departments: ["UMI"] },
  { label: "Urgencias", departments: ["Urgencias"] }
]);

/**
 * True when the record belongs to the service. A record with a department is
 * decided by that department alone. Older stored records have none, so they
 * fall back to their `service` field, which must equal (normalised, never a
 * substring) the service's label or one of its departments.
 */
export const isInServiceDepartments = (record: ContactRecord, item: DirectoryIndexItem): boolean => {
  const department = normalizeSearchQuery(record.organization.department ?? "");
  const matches = (names: readonly string[], value: string) => names.some((name) => normalizeSearchQuery(name) === value);

  if (department !== "") return matches(item.departments, department);

  const service = normalizeSearchQuery(record.organization.service ?? "");
  return matches([item.label, ...item.departments], service);
};
