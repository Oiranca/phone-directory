import { describe, expect, it } from "vitest";
import type { PhoneContact } from "../../shared/types/contact";
import { getDistinctPhones, getPhoneExtensionsToShow } from "./phone-display";

const phone = (id: string, number: string, extension?: string): PhoneContact => ({
  id,
  number,
  extension,
  kind: "internal",
  isPrimary: false,
  confidential: false,
  noPatientSharing: false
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

describe("getDistinctPhones", () => {
  it("drops a later phone whose number repeats an earlier one", () => {
    const phones = [phone("a", "928 111 222"), phone("b", "928111222"), phone("c", "5510")];

    expect(getDistinctPhones(phones).map((entry) => entry.id)).toEqual(["a", "c"]);
  });

  it("keeps phones whose numbers have no digits", () => {
    const phones = [phone("a", "ext"), phone("b", "ext")];

    expect(getDistinctPhones(phones)).toHaveLength(2);
  });
});
