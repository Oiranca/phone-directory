import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { KNOWN_BACKEND_REASONS } from "./backendReasons";

const rustDirectory = join(process.cwd(), "src-tauri", "src");
const rustSource = readdirSync(rustDirectory)
  .filter((name) => name.endsWith(".rs"))
  .map((name) => readFileSync(join(rustDirectory, name), "utf8"))
  .join("\n");

describe("KNOWN_BACKEND_REASONS", () => {
  it.each(KNOWN_BACKEND_REASONS)("is still said by the backend: %s", (reason) => {
    expect(rustSource).toContain(`"${reason}"`);
  });

  it("lists every reason once", () => {
    expect(new Set(KNOWN_BACKEND_REASONS).size).toBe(KNOWN_BACKEND_REASONS.length);
  });
});
