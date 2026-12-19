import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const ROOT = path.resolve(__dirname, "..", "..");
const readJson = (relativePath: string) =>
  JSON.parse(fs.readFileSync(path.join(ROOT, relativePath), "utf8")) as Record<string, any>;

const tauriConfig = readJson("src-tauri/tauri.conf.json");
const packageScripts = readJson("package.json").scripts as Record<string, string>;

// `pnpm run <script>` names in a command line, e.g. `pnpm run build`.
const pnpmScriptNames = (command: string): string[] =>
  [...command.matchAll(/pnpm run ([\w:.-]+)/g)].map((match) => match[1]!);

describe("src-tauri/tauri.conf.json build hooks", () => {
  it.each(["beforeDevCommand", "beforeBuildCommand"])(
    "%s runs only scripts that exist in package.json",
    (hook) => {
      const command = tauriConfig.build[hook] as string;
      const scripts = pnpmScriptNames(command);

      expect(scripts.length).toBeGreaterThan(0);
      for (const script of scripts) {
        expect(packageScripts, `${hook} runs "pnpm run ${script}"`).toHaveProperty(script);
      }
    }
  );
});
