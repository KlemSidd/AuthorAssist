import assert from "node:assert/strict";
import test from "node:test";
import { CHANGELOG_WIDTH, changelogItem } from "./lib/changelog.mjs";

test("a short subject stays on one line", () => {
  assert.equal(changelogItem("ci: build on 24.04"), "  * ci: build on 24.04");
});

test("a long subject wraps at 80 columns with a four-space indent", () => {
  const out = changelogItem(
    "feat: saved providers, session model and reserve, Workshop sessions, Selection rewrite backend",
  );
  const lines = out.split("\n");
  assert.ok(lines.length > 1);
  assert.ok(lines[0].startsWith("  * feat:"));
  for (const line of lines) assert.ok(line.length <= CHANGELOG_WIDTH, line);
  for (const line of lines.slice(1)) assert.ok(line.startsWith("    ") && !line.startsWith("     "), line);
  assert.equal(
    lines.map((l) => l.trim()).join(" ").replace(/^\* /, ""),
    "feat: saved providers, session model and reserve, Workshop sessions, Selection rewrite backend",
  );
});

test("a word longer than the line is kept whole", () => {
  const long = "x".repeat(90);
  assert.equal(changelogItem(`see ${long}`), `  * see\n    ${long}`);
});
