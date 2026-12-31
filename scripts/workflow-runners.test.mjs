// A pull request can change the code and the workflow a job runs. No job may
// run on a self-hosted machine, and no workflow may give a fork's code a
// write token through pull_request_target or workflow_run.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";

const dir = new URL("../.github/workflows/", import.meta.url);
const hosted = /^(ubuntu|windows|macos)-[a-z0-9.-]+$/;

for (const name of readdirSync(dir).filter((f) => /\.ya?ml$/.test(f))) {
  const text = readFileSync(new URL(name, dir), "utf8");

  test(`${name} runs only on GitHub-hosted runners`, () => {
    const runners = [...text.matchAll(/^\s*runs-on:(.*)$/gm)].map((m) => m[1].trim());
    assert.ok(runners.length > 0, "no runs-on found");
    for (const runner of runners) {
      assert.match(runner, hosted);
    }
  });

  test(`${name} does not run fork code with a write token`, () => {
    assert.doesNotMatch(text, /^\s*-?\s*(pull_request_target|workflow_run)\b/m);
  });
}

test("release builds restore no cache", () => {
  const release = readFileSync(new URL("release.yml", dir), "utf8");
  assert.doesNotMatch(release, /rust-cache|actions\/cache/);
});
