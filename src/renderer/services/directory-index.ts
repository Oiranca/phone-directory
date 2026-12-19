export interface DirectoryIndexItem {
  /** Text shown in the Agenda sub-navigation and as the modal title. */
  label: string;
  /** URL-safe id used in the `servicio` search parameter. */
  slug: string;
  /** Search text whose results the modal lists; matched by the regular directory search. */
  query: string;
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

const sortByLabel = (entries: Array<Pick<DirectoryIndexItem, "label" | "query">>): readonly DirectoryIndexItem[] =>
  entries
    .map((entry) => ({ ...entry, slug: toSlug(entry.label) }))
    .sort((a, b) => collator.compare(a.label, b.label));

// One entry per option of the agenda index sheets, alphabetical (Spanish
// collation, accents ignored). Entries with their own navigation section (Juan
// Carlos I, Polivalente, Centros de Salud, Salud Mental, Buscas) are not listed.
//
// The importers tag every contact with its sheet's name as `department`, so an
// item's query is the label itself and finds that sheet once it is imported.
// The one exception is Supervisores: "Supervisores-as" is the name of the
// sheet that holds every supervisor.
//
// A service's contacts are found with the same free-text search as the Agenda
// (searchRecords), on purpose, not by exact department equality.
export const DIRECTORY_INDEX_ITEMS: readonly DirectoryIndexItem[] = sortByLabel([
  { label: "Admisión central", query: "Admisión central" },
  { label: "Almacenes", query: "Almacenes" },
  { label: "Atención al usuario", query: "Atención al usuario" },
  { label: "Citas", query: "Citas" },
  { label: "Consultas externas planta 5", query: "Consultas externas planta 5" },
  { label: "Corporativos", query: "Corporativos" },
  { label: "Direcciones y subdirecciones", query: "Direcciones y subdirecciones" },
  { label: "Emergencias", query: "Emergencias" },
  { label: "Geriatría", query: "Geriatría" },
  { label: "Hospitales de día", query: "Hospitales de día" },
  { label: "Laboratorios", query: "Laboratorios" },
  { label: "Plantas Hospitalización", query: "Plantas Hospitalización" },
  { label: "Quirófanos", query: "Quirófanos" },
  { label: "Rayos", query: "Rayos" },
  { label: "Rehabilitación", query: "Rehabilitación" },
  { label: "Secretarías", query: "Secretarías" },
  { label: "Sindicatos", query: "Sindicatos" },
  { label: "Supervisores", query: "Supervisores-as" },
  { label: "Telecomunicaciones", query: "Telecomunicaciones" },
  { label: "Trabajadoras sociales", query: "Trabajadoras sociales" },
  { label: "UMI", query: "UMI" },
  { label: "Urgencias", query: "Urgencias" }
]);
