/**
 * Run `npm audit --omit=dev` for the existing test job.
 *
 * `--omit=dev` drops development-only advisories, so an eslint or vitest
 * advisory does not fail the job. A production advisory does.
 *
 * An ignore lives in `npm-audit-ignores.json`. Each entry has the advisory
 * id (GHSA), an expiry date, and why the upgrade cannot land yet. An expired
 * ignore fails the job.
 */
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const entries = JSON.parse(readFileSync(resolve(repo, "npm-audit-ignores.json"), "utf8"));
if (!Array.isArray(entries)) {
  console.error("npm-audit-ignores.json must be a list of { id, expires, reason }.");
  process.exit(1);
}

const today = new Date().toISOString().slice(0, 10);
const ignored = new Set();
for (const entry of entries) {
  const id = entry?.id;
  const expires = entry?.expires;
  const reason = entry?.reason;
  const idOk = typeof id === "string" && /^GHSA-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{4}$/.test(id);
  const dateOk = typeof expires === "string" && /^\d{4}-\d{2}-\d{2}$/.test(expires);
  const reasonOk = typeof reason === "string" && reason.trim().length >= 20;
  if (!idOk || !dateOk || !reasonOk) {
    console.error(
      `Ignore ${id ?? "?"} needs an advisory id, an expiry (YYYY-MM-DD), and why the upgrade cannot land yet.`,
    );
    process.exit(1);
  }
  if (expires < today) {
    console.error(
      `${id} expired on ${expires}. Upgrade the package or replace the ignore with a new expiry and why the upgrade cannot land yet.`,
    );
    process.exit(1);
  }
  ignored.add(id);
}

const result = spawnSync("npm", ["audit", "--omit=dev", "--json"], {
  cwd: repo,
  encoding: "utf8",
});
if (result.error) {
  console.error(`npm audit failed to start (${result.error.message}).`);
  process.exit(1);
}
let report;
try {
  report = JSON.parse(result.stdout || "{}");
} catch (err) {
  console.error(result.stderr);
  console.error(`npm audit --omit=dev did not return JSON (${err}).`);
  process.exit(1);
}

const vulns = report.vulnerabilities ?? {};
const missed = [];
for (const [name, meta] of Object.entries(vulns)) {
  const ids = new Set();
  for (const via of meta.via ?? []) {
    if (typeof via === "string") {
      if (via.startsWith("GHSA-")) ids.add(via);
      continue;
    }
    if (typeof via?.url === "string") {
      const match = via.url.match(/GHSA-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{4}/);
      if (match) ids.add(match[0]);
    }
    if (typeof via?.source === "string" && via.source.startsWith("GHSA-")) ids.add(via.source);
  }
  if (ids.size === 0) {
    missed.push(`${name} has a production advisory with no GHSA id. Upgrade it.`);
    continue;
  }
  for (const id of ids) {
    if (!ignored.has(id)) {
      missed.push(
        `${name} ${id} is a production advisory. Upgrade it, or add an ignore with an expiry and why the upgrade cannot land yet.`,
      );
    }
  }
}

if (missed.length > 0) {
  for (const line of missed) console.error(line);
  process.exit(1);
}
