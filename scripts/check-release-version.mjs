#!/usr/bin/env node
/**
 * A release tag `vX.Y.Z` must match the version in every manifest that names
 * one. The packages take their version from tauri.conf.json, so a mismatch
 * ships a .deb/.rpm whose version disagrees with the tag.
 *
 *   node scripts/check-release-version.mjs v0.1.0
 *   node scripts/check-release-version.mjs          # prints the version only
 */
import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");

function cargoWorkspaceVersion() {
  const toml = read("Cargo.toml");
  const section = toml.match(/^\[workspace\.package\]([\s\S]*?)(?=^\[|$(?![\s\S]))/m);
  const version = section?.[1].match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (!version) throw new Error("Cargo.toml: no [workspace.package] version");
  return version;
}

const found = {
  "Cargo.toml [workspace.package]": cargoWorkspaceVersion(),
  "package.json": JSON.parse(read("package.json")).version,
  "apps/desktop/package.json": JSON.parse(read("apps/desktop/package.json")).version,
  "apps/desktop/src-tauri/tauri.conf.json": JSON.parse(
    read("apps/desktop/src-tauri/tauri.conf.json"),
  ).version,
  "apps/desktop/src-tauri/linux/io.authorassist.desktop.metainfo.xml (newest <release>)": read(
    "apps/desktop/src-tauri/linux/io.authorassist.desktop.metainfo.xml",
  ).match(/<release\s+version="([^"]+)"/)?.[1],
};

const versions = new Set(Object.values(found));
let ok = true;
if (versions.size !== 1) {
  console.error("Manifest versions disagree:");
  for (const [file, v] of Object.entries(found)) console.error(`  ${file}: ${v}`);
  ok = false;
}

const tag = process.argv[2];
const [version] = versions;
if (tag !== undefined) {
  const want = tag.replace(/^refs\/tags\//, "").replace(/^v/, "");
  for (const [file, v] of Object.entries(found)) {
    if (v !== want) {
      console.error(`${file}: ${v}, tag ${tag} wants ${want}`);
      ok = false;
    }
  }
} else if (ok) {
  console.log(version);
}

if (!ok) process.exit(1);
