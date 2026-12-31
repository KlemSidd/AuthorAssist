/**
 * Run `cargo deny check` for the test job and the weekly audit (#338).
 *
 * `deny.toml` holds the policy: advisories, licenses, bans, and sources, for
 * the crates built on a shipped target only. A vulnerability fails the job.
 * Unsound and yanked fail unless ignored. Unmaintained stays a warning.
 *
 * An ignore lives in `.cargo/audit-ignores.json`. Each entry has the advisory
 * id, an expiry date, and why the upgrade cannot land yet (at least 20
 * characters). An expired ignore fails the job. This script writes those
 * entries into a temporary copy of `deny.toml`. An `ignore` list written in
 * `deny.toml` itself is refused, because it has no expiry.
 *
 * Usage: node scripts/cargo-deny.mjs [check ...]   (default: all checks)
 */
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ignoreFile = resolve(repo, ".cargo/audit-ignores.json");
const denyFile = resolve(repo, "deny.toml");

function fail(message) {
  console.error(message);
  process.exit(1);
}

/** Ignores from the JSON file. Throws on a malformed or expired entry. */
export function readIgnores(entries, today) {
  if (!Array.isArray(entries)) {
    throw new Error(".cargo/audit-ignores.json must be a list of { id, expires, reason }.");
  }
  const out = [];
  for (const entry of entries) {
    const id = entry?.id;
    const expires = entry?.expires;
    const reason = entry?.reason;
    const idOk = typeof id === "string" && /^RUSTSEC-\d{4}-\d{4}$/.test(id);
    const dateOk = typeof expires === "string" && /^\d{4}-\d{2}-\d{2}$/.test(expires);
    const reasonOk = typeof reason === "string" && reason.trim().length >= 20;
    if (!idOk || !dateOk || !reasonOk) {
      throw new Error(
        `Ignore ${id ?? "?"} needs an advisory id, an expiry (YYYY-MM-DD), and why the upgrade cannot land yet.`,
      );
    }
    if (expires < today) {
      throw new Error(
        `${id} expired on ${expires}. Upgrade the crate or replace the ignore with a new expiry and why the upgrade cannot land yet.`,
      );
    }
    out.push({ id, reason: reason.trim(), expires });
  }
  return out;
}

/** True when `[advisories]` in deny.toml sets its own `ignore`. */
export function hasInlineIgnore(toml) {
  let section = "";
  for (const raw of toml.split("\n")) {
    const line = raw.trim();
    const header = /^\[([^\]]+)\]$/.exec(line);
    if (header) {
      section = header[1].trim();
      continue;
    }
    if (section === "advisories" && /^ignore\s*=/.test(line)) return true;
  }
  return false;
}

/** deny.toml with the ignore list added under `[advisories]`. */
export function withIgnores(toml, ignores) {
  const rows = ignores.map(
    ({ id, reason, expires }) =>
      `    { id = ${JSON.stringify(id)}, reason = ${JSON.stringify(`${reason} (expires ${expires})`)} },`,
  );
  const block = ["ignore = [", ...rows, "]"].join("\n");
  if (!/^\[advisories\]$/m.test(toml)) throw new Error("deny.toml has no [advisories] section.");
  return toml.replace(/^\[advisories\]$/m, `[advisories]\n${block}`);
}

function main() {
  if (existsSync(resolve(repo, ".cargo/audit.toml"))) {
    fail(
      ".cargo/audit.toml bypasses the expiry check. Put the ignore in .cargo/audit-ignores.json with the advisory id, an expiry, and why the upgrade cannot land yet.",
    );
  }
  const toml = readFileSync(denyFile, "utf8");
  if (hasInlineIgnore(toml)) {
    fail(
      "deny.toml sets [advisories] ignore, which has no expiry. Put the ignore in .cargo/audit-ignores.json instead.",
    );
  }
  const today = new Date().toISOString().slice(0, 10);
  let generated;
  try {
    const ignores = readIgnores(JSON.parse(readFileSync(ignoreFile, "utf8")), today);
    generated = withIgnores(toml, ignores);
  } catch (error) {
    fail(error.message);
  }

  const dir = mkdtempSync(join(tmpdir(), "aa-deny-"));
  const config = join(dir, "deny.toml");
  writeFileSync(config, generated);

  const checks = process.argv.slice(2);
  const bin = process.env.CARGO_DENY || "cargo-deny";
  const run = (format, stdio) =>
    spawnSync(
      bin,
      [
        ...(format === "json" ? ["--format", "json"] : ["--color", "always"]),
        "--config",
        config,
        "--manifest-path",
        resolve(repo, "Cargo.toml"),
        "check",
        // Hundreds of duplicate-version warnings would each print a tree.
        // `cargo tree -i <crate> --target all` shows the path when needed.
        "--hide-inclusion-graph",
        ...(checks.length ? checks : ["all"]),
      ],
      { cwd: repo, stdio, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
    );

  try {
    const shown = run("human", "inherit");
    if (shown.error) {
      fail(
        `cargo deny failed to start (${shown.error.message}). Install cargo-deny 0.22.2 and put it on PATH.`,
      );
    }
    if (shown.status === 0) process.exit(0);
    // cargo-deny has no warning level for unmaintained that still honours
    // ignores (`--warn unmaintained` re-reports ignored ones). Look at what
    // failed: an unignored unmaintained advisory alone stays a warning.
    const json = run("json", ["ignore", "ignore", "pipe"]);
    const errors = errorCodes(json.stderr ?? "");
    if (errors.length > 0 && errors.every((code) => code === "unmaintained")) {
      console.error(
        `\n${errors.length} unmaintained advisory warning(s) above. Unmaintained does not fail the job (#338); add an ignore with an expiry once the blocker is known.`,
      );
      process.exit(0);
    }
    process.exit(shown.status ?? 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Codes of error-level diagnostics in cargo-deny's JSON output. */
export function errorCodes(output) {
  const codes = [];
  for (const line of output.split("\n")) {
    if (!line.trim().startsWith("{")) continue;
    let row;
    try {
      row = JSON.parse(line);
    } catch {
      continue;
    }
    if (row?.type === "diagnostic" && row.fields?.severity === "error") {
      codes.push(String(row.fields.code ?? "unknown"));
    }
  }
  return codes;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
