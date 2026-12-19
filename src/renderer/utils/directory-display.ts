import type { ContactRecord, PhoneContact } from "../../shared/types/contact";
import type { PrivacyFlag } from "../services/search.service";
import { normalizeDisplayName } from "../../shared/utils/matching";
import { formatLocationFloor, formatLocationRoom } from "../../shared/utils/contacts";
import { getHealthCenterName, matchesDirectoryCenter } from "../services/directory-centers";

// A service/area value is only worth its own line when it adds
// information beyond the displayName already shown above it — several real
// records (e.g. "Helipuerto (Secretaría)") have a `service` value that is a
// verbatim duplicate of displayName, which otherwise renders as a redundant
// repeated line right under the title. Case/whitespace-insensitive equality
// is enough here — no fuzzy matching needed, this is only meant to catch
// literal duplicates, not near-misses.
export const isDuplicateOfDisplayName = (value: string | null | undefined, displayName: string): boolean =>
  typeof value === "string" && value.trim().toLowerCase() === displayName.trim().toLowerCase();

// Exact equality (isDuplicateOfDisplayName) isn't enough to catch
// cases like service="Cocina Francisco Artíles" / displayName="Francisco
// Artíles" — service already contains the full name as a substring, so
// composing "{service} - {displayName}" still renders a visible duplication
// ("Cocina Francisco Artíles - Francisco Artíles"). Compares using the
// shared NFKD normalizer (normalizeDisplayName) so the check is both
// case- and accent-insensitive.
const serviceContainsDisplayName = (service: string, displayName: string): boolean => {
  const normalizedDisplayName = normalizeDisplayName(displayName);
  return normalizedDisplayName.length > 0 && normalizeDisplayName(service).includes(normalizedDisplayName);
};

export const isComposedHealthCenterName = (record: ContactRecord): boolean => {
  const center = getHealthCenterName(record);
  const service = record.organization.service;
  return Boolean(center && service && (matchesDirectoryCenter(record, "health-centers") || matchesDirectoryCenter(record, "local-clinics"))) &&
    normalizeDisplayName(record.displayName) === normalizeDisplayName(`${center} - ${service}`);
};

export const buildLocationTitleFallback = (location: ContactRecord["location"]): string => {
  const seen = new Set<string>();
  return [
    location?.center,
    location?.building,
    formatLocationFloor(location?.floor),
    formatLocationRoom(location?.room),
    location?.text
  ]
    .filter((value): value is string => {
      const normalized = value ? normalizeDisplayName(value) : "";
      if (!normalized || seen.has(normalized)) {
        return false;
      }
      seen.add(normalized);
      return true;
    })
    .join(" · ");
};

// The service alone (e.g. "Alergia") is often the detail that makes
// a contact identifiable at a glance, but it was buried inside the card body
// instead of the title. Compose "{service} - {displayName}" when the service
// adds real context beyond what it already states.
//
// "Adds real context" means service does NOT already contain
// displayName as a substring (case/accent-insensitive) — a strict superset
// of the exact-equality case above, so "Helipuerto (Secretaría)" (whose
// service exactly duplicates displayName) still keeps its title unchanged,
// and "Cocina Francisco Artíles" (whose service merely contains displayName)
// now renders as just "Cocina Francisco Artíles" instead of duplicating the
// name a second time.
export const buildDisplayTitle = (record: ContactRecord): string => {
  const { displayName, location, organization } = record;
  const { service } = organization;
  if (!service) {
    return displayName;
  }

  // Imported rows without Nombre store Servicio as displayName. In that case,
  // use location as the secondary title context; a genuine name still wins.
  if (!displayName.trim() || isDuplicateOfDisplayName(service, displayName)) {
    const locationFallback = buildLocationTitleFallback(location);
    return locationFallback && !isDuplicateOfDisplayName(service, locationFallback)
      ? `${service} - ${locationFallback}`
      : service;
  }

  if (isComposedHealthCenterName(record)) {
    return displayName;
  }

  return serviceContainsDisplayName(service, displayName) ? service : `${service} - ${displayName}`;
};

// Card and detail flags describe every phone, including non-preferred ones.
export const getPhoneInlinePrivacyFlags = (phones: PhoneContact[]): PrivacyFlag[] => {
  const flags: PrivacyFlag[] = [];

  if (phones.some((phone) => phone.confidential)) {
    flags.push("Confidencial");
  }

  if (phones.some((phone) => phone.noPatientSharing)) {
    flags.push("No facilitar a pacientes");
  }

  return flags;
};

