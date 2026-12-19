import { describe, expect, it } from "vitest";
import { userFacingMessage } from "./backendMessage";

describe("userFacingMessage", () => {
  it("passes a Spanish refusal through", () => {
    expect(userFacingMessage("El archivo publicado no contiene un directorio.", "fallback")).toBe(
      "El archivo publicado no contiene un directorio."
    );
  });

  it("hides internal lowercase English errors and non-strings", () => {
    expect(userFacingMessage("contact write lock failed", "fallback")).toBe("fallback");
    expect(userFacingMessage(new Error("El x"), "fallback")).toBe("fallback");
    expect(userFacingMessage("", "fallback")).toBe("fallback");
  });
});
