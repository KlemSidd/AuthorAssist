/**
 * Lists finished worktrees, merged local branches, and orphaned build folders.
 * With `--apply` it removes them. The rule is in AGENTS.md, "Workspaces and
 * build folders".
 *
 *   node scripts/clean-workspaces.mjs           # list only
 *   node scripts/clean-workspaces.mjs --apply
 *
 * Something is finished when origin/main contains its commit, nothing in it is
 * uncommitted, no process is working in it, and it was idle for a day. The day
 * protects a new worktree or branch, which has no commits of its own yet and so
 * also looks merged. The main checkout, the checkout this runs from, locked and
 * detached worktrees, and unmerged branches are always kept.
 */
import { execFileSync } from "node:child_process";
import { existsSync, lstatSync, readFileSync, readdirSync, readlinkSync, realpathSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join, sep } from "node:path";
import { pathToFileURL } from "node:url";

const DAY = 24 * 60 * 60 * 1000;
/** Build folders are `~/.cache/aa-target-<worktree folder name>`. */
const CACHE_PREFIX = "aa-target-";
/** Written at run time by older builds; never work. */
const NOISE = new Set(["?? audit.log"]);

function mtime(path) {
  try {
    return lstatSync(path).mtimeMs;
  } catch {
    return 0;
  }
}

/** `git worktree list --porcelain` as objects. */
export function parseWorktrees(text) {
  return text
    .trim()
    .split(/\n\n+/)
    .filter(Boolean)
    .map((block) => {
      const row = { path: "", branch: null, locked: false, prunable: false };
      for (const line of block.split("\n")) {
        const [key, ...rest] = line.split(" ");
        const value = rest.join(" ");
        if (key === "worktree") row.path = value;
        else if (key === "branch") row.branch = value.replace("refs/heads/", "");
        else if (key === "locked") row.locked = true;
        else if (key === "prunable") row.prunable = true;
      }
      return row;
    });
}

/** Folders some process works in or builds into. Null where /proc is missing. */
function busyFolders() {
  if (!existsSync("/proc/self/cwd")) return null;
  const out = new Set();
  for (const pid of readdirSync("/proc")) {
    if (!/^\d+$/.test(pid)) continue;
    try {
      out.add(readlinkSync(`/proc/${pid}/cwd`));
      const env = readFileSync(`/proc/${pid}/environ`, "utf8").split("\0");
      const target = env.find((row) => row.startsWith("CARGO_TARGET_DIR="));
      if (target) out.add(target.slice("CARGO_TARGET_DIR=".length));
    } catch {
      // Another user's process, or one that just ended.
    }
  }
  return out;
}

function isBusy(busy, dir) {
  return [...(busy ?? [])].some((path) => path === dir || path.startsWith(dir + sep));
}

export function plan({ cwd, cache = join(homedir(), ".cache"), now = Date.now(), busy = busyFolders() }) {
  const git = (args, dir = cwd) => execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trimEnd();
  const inMain = (ref, dir) => {
    try {
      git(["merge-base", "--is-ancestor", ref, "origin/main"], dir);
      return true;
    } catch {
      return false;
    }
  };
  const common = realpathSync(git(["rev-parse", "--path-format=absolute", "--git-common-dir"]));
  const here = realpathSync(git(["rev-parse", "--show-toplevel"]));
  const trees = parseWorktrees(git(["worktree", "list", "--porcelain"]));
  const result = { worktrees: [], branches: [], caches: [], kept: [] };
  const gone = new Set();

  trees.forEach((tree, index) => {
    if (index === 0 || tree.prunable || !existsSync(tree.path)) return;
    const keep = (why) => result.kept.push({ what: tree.path, why });
    if (realpathSync(tree.path) === here) return keep("this checkout");
    if (tree.locked) return keep("locked");
    if (!tree.branch) return keep("detached");
    if (!inMain("HEAD", tree.path)) return keep("not merged");
    const status = git(["status", "--porcelain"], tree.path).split("\n").filter(Boolean);
    if (status.some((line) => !NOISE.has(line))) return keep("uncommitted changes");
    if (isBusy(busy, tree.path)) return keep("a process is using it");
    const dir = git(["rev-parse", "--absolute-git-dir"], tree.path);
    // Not `index`: the status above may refresh it.
    if (now - Math.max(mtime(join(dir, "logs/HEAD")), mtime(join(dir, "HEAD"))) < DAY) {
      return keep("used in the last day");
    }
    gone.add(tree.path);
    result.worktrees.push({ path: tree.path, branch: tree.branch });
  });

  const used = new Set(trees.filter((t) => existsSync(t.path) && !gone.has(t.path)).map((t) => t.branch));
  for (const branch of git(["branch", "--format=%(refname:short)"]).split("\n").filter(Boolean)) {
    if (branch === "main" || branch.startsWith("(") || used.has(branch)) continue;
    if (!inMain(`refs/heads/${branch}`)) {
      result.kept.push({ what: branch, why: "branch not merged" });
    } else if (now - mtime(join(common, "logs/refs/heads", branch)) < DAY) {
      result.kept.push({ what: branch, why: "branch used in the last day" });
    } else {
      result.branches.push(branch);
    }
  }

  const alive = new Set(trees.filter((t) => existsSync(t.path) && !gone.has(t.path)).map((t) => basename(t.path)));
  for (const name of existsSync(cache) ? readdirSync(cache) : []) {
    const path = join(cache, name);
    if (!name.startsWith(CACHE_PREFIX) || !lstatSync(path).isDirectory()) continue;
    const keep = (why) => result.kept.push({ what: path, why });
    if (alive.has(name.slice(CACHE_PREFIX.length))) keep("its worktree exists");
    else if (isBusy(busy, path)) keep("a process is using it");
    else if (now - Math.max(mtime(path), mtime(join(path, "debug")), mtime(join(path, "release"))) < DAY) {
      keep("used in the last day");
    } else result.caches.push(path);
  }
  return result;
}

export function apply(found, cwd) {
  const git = (args) => execFileSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  const failed = [];
  const attempt = (what, run) => {
    try {
      run();
    } catch (err) {
      failed.push(`${what}: ${String(err.stderr || err.message).trim()}`);
    }
  };
  git(["worktree", "prune"]);
  for (const { path } of found.worktrees) {
    attempt(path, () => {
      rmSync(join(path, "audit.log"), { force: true });
      // No --force: git refuses if something changed since the check.
      git(["worktree", "remove", path]);
    });
  }
  // -D: `-d` compares with the current branch, not origin/main, checked above.
  for (const branch of found.branches) attempt(branch, () => git(["branch", "-D", branch]));
  for (const path of found.caches) attempt(path, () => rmSync(path, { recursive: true, force: true }));
  return failed;
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const cwd = process.cwd();
  execFileSync("git", ["fetch", "--quiet", "--prune", "origin"], { cwd, stdio: "inherit" });
  const found = plan({ cwd });
  const show = (title, rows) => {
    console.log(`\n${title}: ${rows.length}`);
    for (const row of rows) console.log(`  ${row}`);
  };
  show("Finished worktrees", found.worktrees.map((row) => `${row.path} (${row.branch})`));
  show("Merged branches", found.branches);
  show("Build folders with no worktree", found.caches);
  show("Kept", found.kept.map((row) => `${row.what} (${row.why})`));
  if (process.argv.includes("--apply")) {
    const failed = apply(found, cwd);
    show("Could not remove", failed);
    process.exitCode = failed.length ? 1 : 0;
  } else {
    console.log("\nNothing was removed. Run again with --apply to remove all but the kept ones.");
  }
}
