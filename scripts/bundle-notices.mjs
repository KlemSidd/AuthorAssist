#!/usr/bin/env node
/**
 * Write the license and changelog files the Linux packages install.
 *
 *   apps/desktop/src-tauri/gen/bundle/THIRD-PARTY-NOTICES.txt
 *       Every Rust crate compiled into authorassist or authorassist-mcp, and
 *       every npm package outside devDependencies, with its license text.
 *       MIT, BSD, and Apache-2.0 require these notices to ship with the binary.
 *   apps/desktop/src-tauri/gen/bundle/copyright
 *       Debian machine-readable copyright file for AuthorAssist itself.
 *   apps/desktop/src-tauri/gen/bundle/changelog.gz
 *       Debian-format changelog entry for this version. Not Tauri's
 *       deb.changelog option: that installs under /usr/share/doc/<productName>.
 *
 *   apps/desktop/src-tauri/gen/bundle/THIRD-PARTY-NOTICES.txt.gz
 *       The same, compressed for the .deb (Debian compresses /usr/share/doc).
 *
 * Tauri runs this as build.beforeBundleCommand, from apps/desktop. It calls
 * `cargo metadata`, which reads Cargo.lock and compiles nothing.
 *
 * TAURI_ENV_TARGET_TRIPLE (set by Tauri) picks the platform. Default: the host.
 */
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
import { changelogItem } from "./lib/changelog.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, "apps/desktop/src-tauri/gen/bundle");
const ROOT_BINARIES = ["authorassist", "aa-mcp-bridge"];
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense)([-._].*)?$/i;

const conf = JSON.parse(
  fs.readFileSync(path.join(root, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"),
);
const version = conf.version;
const packageName = kebab(conf.productName);

function kebab(s) {
  return s
    .replace(/([a-z0-9])([A-Z])/g, "$1-$2")
    .replace(/[\s_]+/g, "-")
    .toLowerCase();
}

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  return out.match(/^host: (.+)$/m)[1];
}

function licenseFiles(dir) {
  let names;
  try {
    names = fs.readdirSync(dir);
  } catch {
    return [];
  }
  return names
    .filter((n) => LICENSE_FILE.test(n))
    .filter((n) => fs.statSync(path.join(dir, n)).isFile())
    .sort()
    .map((n) => ({ name: n, text: fs.readFileSync(path.join(dir, n), "utf8").trim() }));
}

/** Crates reachable from the shipped binaries through normal dependencies. */
function rustPackages() {
  const triple = process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple();
  const meta = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--filter-platform", triple],
      { cwd: root, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
    ),
  );
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const members = new Set(meta.workspace_members);
  const start = meta.packages.filter((p) => members.has(p.id) && ROOT_BINARIES.includes(p.name));
  if (start.length !== ROOT_BINARIES.length) {
    throw new Error(`cargo metadata: missing one of ${ROOT_BINARIES.join(", ")}`);
  }
  const seen = new Set();
  const queue = start.map((p) => p.id);
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id)?.deps ?? []) {
      // dep_kinds kind null is a normal dependency. Build and dev dependencies
      // are not in the shipped binary.
      if (dep.dep_kinds.some((k) => k.kind === null)) queue.push(dep.pkg);
    }
  }
  return [...seen]
    .filter((id) => !members.has(id))
    .map((id) => byId.get(id))
    .map((p) => ({
      ecosystem: "Rust crate",
      name: p.name,
      version: p.version,
      license: p.license || (p.license_file ? `see ${p.license_file}` : "unspecified"),
      source: p.repository || "",
      authors: (p.authors || []).map((a) => a.replace(/\s*<[^>]*>/, "")),
      files: licenseFiles(path.dirname(p.manifest_path)),
    }));
}

/** npm packages that are not devDependencies (what Vite can bundle). */
function npmPackages() {
  const lock = JSON.parse(fs.readFileSync(path.join(root, "package-lock.json"), "utf8"));
  const out = [];
  for (const [key, entry] of Object.entries(lock.packages)) {
    if (!key.includes("node_modules/") || entry.dev || entry.link) continue;
    const dir = path.join(root, key);
    let pkg = {};
    try {
      pkg = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
    } catch {
      // Optional platform packages for another OS are not installed.
      if (entry.optional) continue;
    }
    const repo = typeof pkg.repository === "string" ? pkg.repository : pkg.repository?.url;
    out.push({
      ecosystem: "npm package",
      name: pkg.name || key.slice(key.lastIndexOf("node_modules/") + 13),
      version: pkg.version || entry.version,
      license: pkg.license || entry.license || "unspecified",
      source: repo || "",
      authors: [typeof pkg.author === "string" ? pkg.author : pkg.author?.name].filter(Boolean),
      files: licenseFiles(dir),
    });
  }
  return out;
}

function dedupe(list) {
  const seen = new Set();
  return list.filter((p) => {
    const key = `${p.ecosystem}\0${p.name}\0${p.version}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

// Templates for licenses whose text names the copyright holder. A package that
// publishes no license file gets its Cargo/npm authors as the holder.
const TEMPLATES = {
  MIT: (holder) => `MIT License

Copyright (c) ${holder}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`,
  "BSD-3-Clause": (holder) => `Copyright (c) ${holder}

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`,
  "0BSD": (holder) => `Copyright (c) ${holder}

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR
OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.`,
};
// Licenses whose standard text names no holder: copied once from a package
// that ships it.
const STANDARD = {
  "Apache-2.0": /^\s*Apache License\s+Version 2\.0, January 2004/,
  "MPL-2.0": /^\s*Mozilla Public License,? [Vv]ersion 2\.0/,
};
// Where an expression offers a choice, take the first of these it allows.
const PREFERENCE = ["MIT", "Apache-2.0", "BSD-3-Clause", "0BSD", "MPL-2.0"];

function chooseLicense(expr) {
  const ids = new Set(expr.replace(/[()]/g, " ").split(/\s+|\//).filter(Boolean));
  const offersChoice = /\bOR\b|\//.test(expr);
  if (!offersChoice && !/\bAND\b|\bWITH\b/.test(expr)) return ids.has(expr) ? expr : null;
  if (!offersChoice) return null;
  return PREFERENCE.find((id) => ids.has(id)) ?? null;
}

/** Give every package without a license file a text, or throw. */
function fillMissing(packages) {
  const standard = {};
  for (const [id, re] of Object.entries(STANDARD)) {
    for (const p of packages) {
      const f = p.files.find((x) => re.test(x.text));
      if (f) {
        standard[id] = f.text;
        break;
      }
    }
  }
  const unresolved = [];
  for (const p of packages) {
    if (p.files.length) continue;
    const id = chooseLicense(p.license);
    const holder = p.authors.length ? p.authors.join(", ") : `the ${p.name} authors`;
    if (id && TEMPLATES[id]) {
      p.files = [{ name: `${id} (license text not published with the package)`, text: TEMPLATES[id](holder) }];
    } else if (id && standard[id]) {
      p.files = [{ name: `${id} (standard text; not published with the package)`, text: standard[id] }];
    } else {
      unresolved.push(`${p.name} ${p.version}: ${p.license}`);
    }
  }
  if (unresolved.length) {
    throw new Error(`no license text for:\n  ${unresolved.join("\n  ")}`);
  }
}

function notices(packages) {
  // One copy of each distinct license text, listed under every package that uses it.
  const texts = new Map();
  for (const p of packages) {
    for (const f of p.files) {
      const hash = crypto.createHash("sha256").update(f.text).digest("hex");
      if (!texts.has(hash)) texts.set(hash, { text: f.text, users: [] });
      texts.get(hash).users.push(`${p.name} ${p.version} (${f.name})`);
    }
  }
  const lines = [
    "AuthorAssist third-party notices",
    "",
    "AuthorAssist is licensed under the MIT License (see copyright).",
    "It includes the following third-party software.",
    "",
    "Packages",
    "--------",
    "",
  ];
  for (const p of packages) {
    lines.push(`${p.name} ${p.version}  [${p.ecosystem}]  ${p.license}${p.source ? `  ${p.source}` : ""}`);
  }
  lines.push("", "License texts", "-------------", "");
  for (const { text, users } of texts.values()) {
    lines.push("=".repeat(78), "Used by:");
    for (const u of users.sort()) lines.push(`  ${u}`);
    lines.push("-".repeat(78), text, "");
  }
  return lines.join("\n") + "\n";
}

function copyright() {
  const mit = fs.readFileSync(path.join(root, "LICENSE"), "utf8").trim();
  const body = mit
    .split("\n")
    .map((l) => (l.trim() === "" ? " ." : ` ${l}`))
    .join("\n");
  return `Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: AuthorAssist
Comment: Third-party components and their licenses are listed in
 /usr/share/doc/${packageName}/THIRD-PARTY-NOTICES.txt.gz

Files: *
Copyright: 2026 AuthorAssist contributors
License: MIT

License: MIT
${body}
`;
}

function git(args) {
  try {
    return execFileSync("git", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return "";
  }
}

function changelog() {
  // The .deb Maintainer field comes from the desktop crate's authors; the
  // changelog trailer must name the same person.
  const cargoToml = fs.readFileSync(path.join(root, "apps/desktop/src-tauri/Cargo.toml"), "utf8");
  const maintainer = cargoToml.match(/^authors\s*=\s*\["([^"]+)"/m)?.[1];
  if (!maintainer || !/<[^>]+@[^>]+>/.test(maintainer)) {
    throw new Error("apps/desktop/src-tauri/Cargo.toml: authors[0] must be 'Name <email>'");
  }
  const previous = git(["describe", "--tags", "--abbrev=0", "HEAD^"]);
  const range = previous ? `${previous}..HEAD` : "HEAD";
  const subjects = git(["log", "--no-merges", "--format=%s", "-n", "40", range])
    .split("\n")
    .filter(Boolean);
  const items = subjects.length
    ? subjects.map((s) => changelogItem(s))
    : [changelogItem(`Release ${version}.`)];
  // dpkg wants an RFC 2822 date. SOURCE_DATE_EPOCH keeps builds reproducible.
  const epoch = Number(process.env.SOURCE_DATE_EPOCH) || Number(git(["log", "-1", "--format=%ct"])) || Date.now() / 1000;
  const date = new Date(epoch * 1000).toUTCString().replace("GMT", "+0000");
  return `${packageName} (${version}) stable; urgency=medium

${items.join("\n")}

 -- ${maintainer}  ${date}
`;
}

const packages = dedupe([...rustPackages(), ...npmPackages()]).sort((a, b) =>
  a.name.localeCompare(b.name) || a.version.localeCompare(b.version),
);
fillMissing(packages);
fs.mkdirSync(outDir, { recursive: true });
const text = notices(packages);
fs.writeFileSync(path.join(outDir, "THIRD-PARTY-NOTICES.txt"), text);
// mtime 0 in the gzip header keeps the file identical across builds.
fs.writeFileSync(
  path.join(outDir, "THIRD-PARTY-NOTICES.txt.gz"),
  zlib.gzipSync(text, { level: 9 }),
);
fs.writeFileSync(path.join(outDir, "copyright"), copyright());
fs.writeFileSync(path.join(outDir, "changelog.gz"), zlib.gzipSync(changelog(), { level: 9 }));
// writeFileSync keeps an existing file's mode, and Tauri's rpm writer copies
// the mode into the package. Force 0644.
for (const name of fs.readdirSync(outDir)) fs.chmodSync(path.join(outDir, name), 0o644);
console.log(`bundle-notices: ${packages.length} packages, written to ${path.relative(root, outDir)}`);
