import type { EditablePhoneContact, PhoneContact } from "../../shared/types/contact";
import { normalizePhoneForDedup } from "../../shared/utils/matching";

/**
 * A phone without the confidential / noPatientSharing flags of the removed
 * hidden-phone behaviour. Stored data may still carry them; the renderer never
 * sends them back.
 */
export const withoutLegacyPhoneFlags = <T extends PhoneContact | EditablePhoneContact>(phone: T): T => {
  const { confidential: _confidential, noPatientSharing: _noPatientSharing, ...rest } = phone;
  return rest as T;
};

/**
 * Phones of one card without a repeated number, compared digit-normalised.
 * The first phone with a given number wins.
 */
export const getDistinctPhones = (phones: PhoneContact[]): PhoneContact[] => {
  const seen = new Set<string>();

  return phones.filter((phone) => {
    const digits = normalizePhoneForDedup(phone.number);
    if (!digits) {
      return true;
    }
    if (seen.has(digits)) {
      return false;
    }
    seen.add(digits);
    return true;
  });
};

/**
 * Extensions worth printing next to the phones shown together on one card or
 * panel, keyed by phone id. An extension is left out when its digits equal a
 * number already shown there or an extension printed before it.
 */
export const getPhoneExtensionsToShow = (phones: PhoneContact[]): Map<string, string> => {
  const shown = new Set(phones.map((phone) => normalizePhoneForDedup(phone.number)).filter(Boolean));
  const extensions = new Map<string, string>();

  for (const phone of phones) {
    const extension = phone.extension?.trim();
    const digits = extension ? normalizePhoneForDedup(extension) : "";
    if (!extension || !digits || shown.has(digits)) {
      continue;
    }
    shown.add(digits);
    extensions.set(phone.id, extension);
  }

  return extensions;
};
