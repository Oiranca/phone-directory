import { describe, expect, it } from "vitest";
import { getVisiblePhoneLabel } from "./phoneLabel";

describe("getVisiblePhoneLabel", () => {
  it("keeps an ordinary label", () => {
    expect(getVisiblePhoneLabel("Número 2")).toBe("Número 2");
  });

  it.each(["Corto", "corto", "LARGO", " Largo "])("hides the short/long-number label %j", (label) => {
    expect(getVisiblePhoneLabel(label)).toBeUndefined();
  });

  it("hides the imported file name and a missing label", () => {
    expect(getVisiblePhoneLabel("telefonos.json")).toBeUndefined();
    expect(getVisiblePhoneLabel(undefined)).toBeUndefined();
  });
});
