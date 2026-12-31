// The webview's @tauri-apps/* packages must match the Tauri crates they talk
// to (major.minor). A JS call that exists only in a newer release fails at
// run time against an older core, and nothing else in CI sees it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cargoLock = readFileSync(join(root, "Cargo.lock"), "utf8");
const npmLock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8"));

/** Version of the crate named exactly `name` in Cargo.lock, or null. */
function crateVersion(name) {
  const re = new RegExp(`^name = "${name}"\\nversion = "([^"]+)"`, "m");
  return cargoLock.match(re)?.[1] ?? null;
}

/** The version the desktop app resolves for `pkg`: its own node_modules first, then the root. */
function npmVersion(pkg) {
  const packages = npmLock.packages ?? {};
  return (
    packages[`apps/desktop/node_modules/${pkg}`]?.version ?? packages[`node_modules/${pkg}`]?.version ?? null
  );
}

const minor = (v) => v.split(".").slice(0, 2).join(".");

function sameMinor(pkg, crate) {
  const js = npmVersion(pkg);
  const rs = crateVersion(crate);
  assert.ok(js, `${pkg} is not in package-lock.json`);
  assert.ok(rs, `crate ${crate} is not in Cargo.lock`);
  assert.equal(
    minor(js),
    minor(rs),
    `${pkg} ${js} does not match crate ${crate} ${rs}. Tauri crates and @tauri-apps/* move together (docs/dependencies.md). Upgrade both in one PR.`,
  );
}

test("@tauri-apps/api matches the tauri crate", () => sameMinor("@tauri-apps/api", "tauri"));
test("@tauri-apps/cli matches the tauri crate", () => sameMinor("@tauri-apps/cli", "tauri"));
test("@tauri-apps/plugin-dialog matches the tauri-plugin-dialog crate", () =>
  sameMinor("@tauri-apps/plugin-dialog", "tauri-plugin-dialog"));
