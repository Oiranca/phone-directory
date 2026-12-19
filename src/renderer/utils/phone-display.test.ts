import { describe, expect, it } from "vitest";
import type { PhoneContact } from "../../shared/types/contact";
import { getDistinctPhoneValues, getPhoneExtensionsToShow, withoutLegacyPhoneFlags } from "./phone-display";

const phone = (id: string, number: string, extension?: string): PhoneContact => ({
  id,
  number,
  extension,
  kind: "internal",
  isPrimary: false
});

describe("getPhoneExtensionsToShow", () => {
  it("hides an extension equal to another number shown on the same card", () => {
    const phones = [phone("long", "928 11 12 22", "5510"), phone("short", "5510")];

    expect(getPhoneExtensionsToShow(phones).get("long")).toBeUndefined();
  });

  it("keeps an extension that is a distinct value", () => {
    const phones = [phone("long", "928111222", "5510")];

    expect(getPhoneExtensionsToShow(phones).get("long")).toBe("5510");
  });

  it("compares numbers and extensions digit-normalised", () => {
    const phones = [phone("long", "928111222", "55-10"), phone("short", "55 10")];

    expect(getPhoneExtensionsToShow(phones).has("long")).toBe(false);
  });

  it("hides an extension equal to the number of its own phone", () => {
    expect(getPhoneExtensionsToShow([phone("only", "5510", "5510")]).has("only")).toBe(false);
  });

  it("shows an extension shared by two phones only once", () => {
    const phones = [phone("a", "928111222", "5510"), phone("b", "928333444", "5510")];

    const extensions = getPhoneExtensionsToShow(phones);

    expect(extensions.get("a")).toBe("5510");
    expect(extensions.has("b")).toBe(false);
  });

  it("ignores an empty extension", () => {
    expect(getPhoneExtensionsToShow([phone("a", "928111222", "  ")]).size).toBe(0);
  });
});

describe("getPhoneExtensionsToShow with non-numeric extensions", () => {
  it("keeps an extension that is a word", () => {
    expect(getPhoneExtensionsToShow([phone("a", "928111222", "Recepción")]).get("a")).toBe("Recepción");
  });

  it("keeps an extension that mixes digits and letters, even when its digits equal a number", () => {
    const phones = [phone("a", "928111222", "12A"), phone("b", "12")];

    expect(getPhoneExtensionsToShow(phones).get("a")).toBe("12A");
  });

  it("hides a repeated word extension case-insensitively", () => {
    const phones = [phone("a", "928111222", "Recepción"), phone("b", "928333444", " recepción ")];

    expect(getPhoneExtensionsToShow(phones).has("b")).toBe(false);
  });
});

describe("getDistinctPhoneValues", () => {
  it("keeps both extensions of the same number", () => {
    const phones = [phone("a", "928000000", "101"), phone("b", "928000000", "102")];

    expect(getDistinctPhoneValues(phones)).toEqual(["928000000", "101", "102"]);
  });

  it("does not repeat an extension equal to another entry's number", () => {
    const phones = [phone("a", "928111222", "5510"), phone("b", "5 51-0")];

    expect(getDistinctPhoneValues(phones)).toEqual(["928111222", "5510"]);
  });

  it("shows a number that appears twice once", () => {
    const phones = [phone("a", "928 111 222"), phone("b", "928111222")];

    expect(getDistinctPhoneValues(phones)).toEqual(["928 111 222"]);
  });

  it("keeps word and mixed extensions", () => {
    const phones = [phone("a", "928111222", "Recepción"), phone("b", "928333444", "12A")];

    expect(getDistinctPhoneValues(phones)).toEqual(["928111222", "Recepción", "928333444", "12A"]);
  });

  it("ignores empty extensions", () => {
    expect(getDistinctPhoneValues([phone("a", "928111222", "  ")])).toEqual(["928111222"]);
  });
});

describe("withoutLegacyPhoneFlags", () => {
  it("removes the removed hidden-phone flags and keeps every other field", () => {
    const stored = { ...phone("a", "928111222", "5510"), confidential: true, noPatientSharing: true, notes: "Turno de tarde" };

    expect(withoutLegacyPhoneFlags(stored)).toEqual({
      id: "a", number: "928111222", extension: "5510", kind: "internal", isPrimary: false, notes: "Turno de tarde"
    });
  });
});
