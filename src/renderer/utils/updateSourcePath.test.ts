import { describe, expect, it } from "vitest";
import {
  ABSOLUTE_PATH_ERROR,
  BACKUP_FOLDER_ERROR,
  JSON_EXTENSION_ERROR,
  updateSourceRejection,
  validateUpdateSourcePath
} from "./updateSourcePath";

describe("validateUpdateSourcePath", () => {
  it("accepts an empty value, which clears the source", () => {
    expect(validateUpdateSourcePath("   ")).toBe("");
  });

  it.each(["/srv/published/directory.json", "C:\\share\\Directory.JSON", "\\\\server\\share\\d.json"])(
    "accepts the absolute json path %s",
    (path) => {
      expect(validateUpdateSourcePath(path)).toBe("");
    }
  );

  it("rejects a relative path before it checks the extension", () => {
    expect(validateUpdateSourcePath("directory.txt")).toBe(ABSOLUTE_PATH_ERROR);
  });

  it("rejects an absolute path that is not a json file", () => {
    expect(validateUpdateSourcePath("/srv/published/directory.txt")).toBe(JSON_EXTENSION_ERROR);
  });
});

describe("updateSourceRejection", () => {
  it("maps each backend rejection, whether it arrives as a string or an Error", () => {
    expect(updateSourceRejection("update source path must be absolute")).toBe(ABSOLUTE_PATH_ERROR);
    expect(updateSourceRejection(new Error("update source path must end in .json"))).toBe(JSON_EXTENSION_ERROR);
    expect(updateSourceRejection("update source path cannot be inside the backup directory")).toBe(BACKUP_FOLDER_ERROR);
  });

  it("leaves unrelated rejections alone", () => {
    expect(updateSourceRejection("data file path must end in .json")).toBe("");
    expect(updateSourceRejection(undefined)).toBe("");
  });
});
