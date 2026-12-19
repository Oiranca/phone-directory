// cargo-audit-core.mjs — evaluates `cargo audit --json` output against an
// allowlist. Only `vulnerabilities` fail the release; unmaintained, unsound
// and yanked warnings are returned for the manifest.
//
// CLI: node cargo-audit-core.mjs <allowlist-path> < cargo-audit.json
//   stdout: first line = status, following lines = warnings
//   stderr: failure details
//   exit:   0 passed, 2 non-allowlisted vulnerabilities, 3 bad input
//
// Allowlist entries: { id, package, reason, expires: "YYYY-MM-DD" }.
// An entry accepts one advisory id for one package until its expiry date.
import { readFileSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const DATE = /^\d{4}-\d{2}-\d{2}$/;

export function evaluateCargoAudit(rawJson, allowlist, today) {
  const bad = (message) => ({ exitCode: 3, status: "", warnings: [], errors: [message] });

  let report;
  try {
    report = JSON.parse(rawJson);
  } catch {
    return bad("cargo audit did not produce valid JSON (advisory database unreachable?).");
  }
  const vulnerabilities = report?.vulnerabilities?.list;
  if (!Array.isArray(vulnerabilities) || !report?.warnings || typeof report.warnings !== "object") {
    return bad("cargo audit JSON is missing vulnerabilities or warnings.");
  }
  if (!Array.isArray(allowlist)) return bad("allowlist must be a JSON array.");
  for (const entry of allowlist) {
    const complete =
      entry && ["id", "package", "reason", "expires"].every((k) => typeof entry[k] === "string" && entry[k].trim());
    if (!complete || !DATE.test(entry.expires)) {
      return bad(`malformed allowlist entry: ${JSON.stringify(entry)}`);
    }
    if (entry.expires < today) {
      return bad(`allowlist entry ${entry.id} (${entry.package}) expired on ${entry.expires}; re-review it.`);
    }
  }

  const accepted = new Set(allowlist.map((e) => `${e.id}|${e.package}`));
  const errors = vulnerabilities
    .filter((v) => !accepted.has(`${v.advisory?.id}|${v.package?.name}`))
    .map((v) => `NON-ALLOWLISTED: ${v.advisory?.id} ${v.package?.name} ${v.package?.version} — ${v.advisory?.title}`);

  const warnings = Object.entries(report.warnings).flatMap(([kind, list]) =>
    (Array.isArray(list) ? list : []).map(
      (w) => `${kind}: ${w.advisory?.id ?? "no advisory id"} ${w.package?.name} ${w.package?.version}${w.advisory?.title ? ` — ${w.advisory.title}` : ""}`,
    ),
  );

  if (errors.length > 0) return { exitCode: 2, status: "", warnings, errors };
  return {
    exitCode: 0,
    status: `PASSED (allowlist ${allowlist.length} entries; ${warnings.length} warnings)`,
    warnings,
    errors: [],
  };
}

if (realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let allowlist;
  try {
    allowlist = JSON.parse(readFileSync(process.argv[2], "utf8"));
  } catch {
    console.error("cannot read the cargo audit allowlist.");
    process.exit(3);
  }
  const today = new Date().toISOString().slice(0, 10);
  const result = evaluateCargoAudit(readFileSync(0, "utf8"), allowlist, today);
  if (result.exitCode === 0) console.log([result.status, ...result.warnings].join("\n"));
  for (const line of result.errors) console.error(`[cargo-audit] ${line}`);
  process.exit(result.exitCode);
}
