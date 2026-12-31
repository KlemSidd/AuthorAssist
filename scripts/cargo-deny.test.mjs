// Run with `node --test scripts/*.test.mjs`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { errorCodes, hasInlineIgnore, readIgnores, withIgnores } from "./cargo-deny.mjs";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const good = {
  id: "RUSTSEC-2026-0001",
  expires: "2027-01-01",
  reason: "Waits on upstream 2.0, tracked by #1.",
};

test("an ignore needs an id, an expiry, and a reason", () => {
  assert.deepEqual(readIgnores([good], "2026-12-01"), [good]);
  assert.throws(() => readIgnores([{ ...good, expires: undefined }], "2026-12-01"), /expiry/);
  assert.throws(() => readIgnores([{ ...good, reason: "too short" }], "2026-12-01"), /why/);
  assert.throws(() => readIgnores([{ ...good, id: "serde" }], "2026-12-01"), /advisory id/);
  assert.throws(() => readIgnores({}, "2026-12-01"), /must be a list/);
});

test("an expired ignore fails", () => {
  assert.throws(() => readIgnores([good], "2027-01-02"), /expired on 2027-01-01/);
});

test("deny.toml may not carry its own advisory ignore", () => {
  assert.equal(hasInlineIgnore('[advisories]\nignore = ["RUSTSEC-2026-0001"]\n'), true);
  // `ignore` in another section is not an advisory ignore.
  assert.equal(hasInlineIgnore("[advisories]\nyanked = \"deny\"\n[licenses.private]\nignore = true\n"), false);
  assert.equal(hasInlineIgnore(readFileSync(resolve(repo, "deny.toml"), "utf8")), false);
});

test("ignores are written under [advisories] with their expiry", () => {
  const out = withIgnores("[graph]\n[advisories]\nyanked = \"deny\"\n", [good]);
  assert.match(out, /\[advisories\]\nignore = \[\n {4}\{ id = "RUSTSEC-2026-0001", reason = ".*\(expires 2027-01-01\)" \},\n\]\nyanked/);
});

test("the checked-in ignore list is valid today", () => {
  const today = new Date().toISOString().slice(0, 10);
  const entries = JSON.parse(readFileSync(resolve(repo, ".cargo/audit-ignores.json"), "utf8"));
  assert.ok(readIgnores(entries, today).length > 0);
});

test("only error-level diagnostics are counted", () => {
  const rows = [
    { type: "diagnostic", fields: { severity: "error", code: "unmaintained" } },
    { type: "diagnostic", fields: { severity: "warning", code: "duplicate" } },
    { type: "summary", fields: {} },
  ];
  const text = `${rows.map((row) => JSON.stringify(row)).join("\n")}\nnot json\n`;
  assert.deepEqual(errorCodes(text), ["unmaintained"]);
});
