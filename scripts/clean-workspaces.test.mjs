import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { test } from "node:test";
import { apply, plan } from "./clean-workspaces.mjs";

const DAY = 24 * 60 * 60 * 1000;

function setup(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "aa-clean-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = {
    ...process.env,
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_AUTHOR_NAME: "Ada",
    GIT_AUTHOR_EMAIL: "ada@example.com",
    GIT_COMMITTER_NAME: "Ada",
    GIT_COMMITTER_EMAIL: "ada@example.com",
  };
  const main = join(root, "main");
  const git = (args, cwd = main) => execFileSync("git", args, { cwd, env, encoding: "utf8", stdio: "pipe" });
  mkdirSync(main);
  git(["init", "-q", "-b", "main"]);
  writeFileSync(join(main, "a.txt"), "a");
  writeFileSync(join(main, ".gitignore"), "target/\n");
  git(["add", "."]);
  git(["commit", "-qm", "one"]);
  const cache = join(root, "cache");
  mkdirSync(cache);
  /** A worktree with one commit, in main when `merged`. */
  const tree = (name, merged) => {
    const path = join(root, name);
    git(["worktree", "add", "-q", "-b", `feat/${name}`, path]);
    writeFileSync(join(path, `${name}.txt`), name);
    git(["add", "."], path);
    git(["commit", "-qm", name], path);
    if (merged) git(["merge", "-q", "--no-ff", "-m", "merge", `feat/${name}`]);
    mkdirSync(join(cache, `aa-target-${name}`));
    return path;
  };
  const publish = () => git(["update-ref", "refs/remotes/origin/main", "main"]);
  const look = (extra = {}) => plan({ cwd: main, cache, now: Date.now() + 2 * DAY, busy: new Set(), ...extra });
  return { root, main, cache, git, tree, publish, look };
}

test("finished work goes, with its branch and its build folder", (t) => {
  const { main, cache, git, tree, publish, look } = setup(t);
  const done = tree("done", true);
  const open = tree("open", false);
  mkdirSync(join(done, "target"));
  writeFileSync(join(done, "audit.log"), "x");
  publish();
  const found = look();
  assert.deepEqual(found.worktrees.map((row) => row.path), [done]);
  assert.deepEqual(found.branches, ["feat/done"]);
  assert.deepEqual(found.caches, [join(cache, "aa-target-done")]);
  assert.deepEqual(apply(found, main), []);
  assert.ok(!existsSync(done));
  assert.ok(!existsSync(join(cache, "aa-target-done")));
  assert.ok(existsSync(open));
  assert.ok(existsSync(join(cache, "aa-target-open")));
  assert.match(git(["branch"]), /feat\/open/);
  assert.doesNotMatch(git(["branch"]), /feat\/done/);
});

test("anything in use, recent, or unsaved stays", (t) => {
  const { main, git, tree, publish, look, root } = setup(t);
  const edited = tree("edited", true);
  writeFileSync(join(edited, "new.txt"), "unsaved");
  const busy = tree("busy", true);
  const locked = tree("locked", true);
  git(["worktree", "lock", locked]);
  const detached = join(root, "detached");
  git(["worktree", "add", "-q", "--detach", detached]);
  publish();
  const found = look({ busy: new Set([join(busy, "crates")]) });
  assert.deepEqual(found.worktrees, []);
  assert.deepEqual(found.branches, []);
  assert.deepEqual(found.caches, []);
  const why = Object.fromEntries(found.kept.map((row) => [basename(row.what), row.why]));
  assert.equal(why.edited, "uncommitted changes");
  assert.equal(why.busy, "a process is using it");
  assert.equal(why.locked, "locked");
  assert.equal(why.detached, "detached");

  // A worktree made a moment ago has no commits yet, so it looks merged.
  git(["worktree", "unlock", locked]);
  const now = look({ now: Date.now() });
  assert.deepEqual([now.worktrees, now.branches, now.caches], [[], [], []]);
  // Work that appears between the look and the removal is not lost.
  const late = look();
  writeFileSync(join(locked, "late.txt"), "just typed");
  const failed = apply(late, main);
  assert.ok(existsSync(join(locked, "late.txt")));
  assert.ok(failed.some((row) => row.startsWith(locked)));
});
