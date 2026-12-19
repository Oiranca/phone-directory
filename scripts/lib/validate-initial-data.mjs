// Validates an app-managed data directory and snapshots contacts.json,
// beepers.json and (optionally) settings.json into a private directory.
// Usage: node validate-initial-data.mjs <source-dir> <snapshot-dir>
// Prints the snapshotted file names, comma separated. Exits 2 on invalid data.
// Accepts only regular files (no symbolic links), a contacts.json and
// beepers.json with a records array, and a settings.json whose managedPaths
// flags are both true.
import fs from "node:fs";
import path from "node:path";

const [source, snapshot] = process.argv.slice(2);
const fail = (message) => {
  console.error(`[release-usb-tauri] Invalid initialized data: ${message}`);
  process.exit(2);
};

if (!source || !snapshot) fail("internal source configuration is missing.");

let sourceStat;
try {
  sourceStat = fs.lstatSync(source);
} catch {
  fail("source directory does not exist or cannot be read.");
}
if (!sourceStat.isDirectory() || sourceStat.isSymbolicLink()) {
  fail("source must be a real directory, not a file or symbolic link.");
}

const readManagedJson = (name, required) => {
  const filePath = path.join(source, name);
  let stat;
  try {
    stat = fs.lstatSync(filePath);
  } catch (error) {
    if (!required && error?.code === "ENOENT") return null;
    fail(`${name} is required and must be readable.`);
  }
  if (!stat.isFile() || stat.isSymbolicLink()) {
    fail(`${name} must be a regular file, not a symbolic link.`);
  }
  try {
    return { filePath, value: JSON.parse(fs.readFileSync(filePath, "utf8")) };
  } catch {
    fail(`${name} is not valid JSON.`);
  }
};

const contacts = readManagedJson("contacts.json", true);
if (!contacts.value || typeof contacts.value !== "object" || Array.isArray(contacts.value) || !Array.isArray(contacts.value.records)) {
  fail("contacts.json must be a directory dataset with a records array.");
}

const beepers = readManagedJson("beepers.json", true);
if (
  !beepers.value ||
  typeof beepers.value !== "object" ||
  Array.isArray(beepers.value) ||
  !Array.isArray(beepers.value.records) ||
  (beepers.value.importedRecords !== undefined && !Array.isArray(beepers.value.importedRecords))
) {
  fail("beepers.json must contain records and optional importedRecords arrays.");
}

const settings = readManagedJson("settings.json", false);
if (settings) {
  const managed = settings.value?.managedPaths;
  if (
    !settings.value ||
    typeof settings.value !== "object" ||
    Array.isArray(settings.value) ||
    managed?.dataFilePath !== true ||
    managed?.backupDirectoryPath !== true
  ) {
    fail("settings.json can only be packaged when both managedPaths flags are true.");
  }
}

const files = [contacts, beepers, settings].filter(Boolean);
for (const file of files) {
  fs.copyFileSync(file.filePath, path.join(snapshot, path.basename(file.filePath)));
  fs.chmodSync(path.join(snapshot, path.basename(file.filePath)), 0o600);
}
process.stdout.write(files.map((file) => path.basename(file.filePath)).join(", "));
