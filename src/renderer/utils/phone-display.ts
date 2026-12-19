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
 * Identity of a printed value. Plain numbers compare by their digits, so
 * "928 11 12 22" and "928111222" are one value; anything with letters
 * ("Recepción", "12A") compares as trimmed lowercase text.
 */
const PLAIN_NUMBER = /^[\d\s().+-]+$/;
const valueKey = (value: string): string => {
  const text = value.trim();
  const digits = normalizePhoneForDedup(text);
  return digits && PLAIN_NUMBER.test(text) ? digits : text.toLocaleLowerCase("es");
};

/**
 * Every distinct value (numbers and extensions) of the phones shown together
 * on a list or modal card, once each, in order.
 */
export const getDistinctPhoneValues = (phones: PhoneContact[]): string[] => {
  const seen = new Set<string>();
  const values: string[] = [];

  for (const phone of phones) {
    for (const value of [phone.number, phone.extension ?? ""]) {
      const text = value.trim();
      if (text && !seen.has(valueKey(text))) {
        seen.add(valueKey(text));
        values.push(text);
      }
    }
  }

  return values;
};

/**
 * Extensions worth printing next to the phones shown together on the detail
 * panel, keyed by phone id. An extension is left out when it equals a number
 * shown there or an extension printed before it.
 */
export const getPhoneExtensionsToShow = (phones: PhoneContact[]): Map<string, string> => {
  const shown = new Set(phones.map((phone) => valueKey(phone.number)).filter(Boolean));
  const extensions = new Map<string, string>();

  for (const phone of phones) {
    const extension = phone.extension?.trim();
    if (!extension || shown.has(valueKey(extension))) {
      continue;
    }
    shown.add(valueKey(extension));
    extensions.set(phone.id, extension);
  }

  return extensions;
};
