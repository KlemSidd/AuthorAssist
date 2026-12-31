import { expect, test } from "./fixtures";
import type { Page } from "@playwright/test";
import { installMockTauri } from "./mock-tauri.js";

async function universeMenu(page: Page, id: string) {
  await page.getByTestId(`library-case-${id}`).getByRole("button", { name: "Universe actions" }).click();
}

test.describe("library: rename and delete a universe", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(installMockTauri);
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  });

  test("rename changes the case and the open universe", async ({ page }) => {
    await universeMenu(page, "u1");
    await page.getByRole("menuitem", { name: "Rename universe…" }).click();
    const form = page.getByTestId("library-rename");
    await expect(form).toContainText("Name of “Ember Sea”");
    await form.getByRole("textbox").fill("Ember Tide");
    await form.getByRole("button", { name: "Rename" }).click();
    await expect(form).toHaveCount(0);
    const tide = page.getByTestId("library-case-u1");
    await expect(tide).toContainText("Ember Tide");
    await tide.getByRole("button", { name: "The Wake", exact: true }).click();
    await expect(page.locator(".menubar")).toContainText("Ember Tide");
  });

  test("delete asks for the name, then removes only that universe", async ({ page }) => {
    await universeMenu(page, "u2");
    await page.getByRole("menuitem", { name: "Delete universe…" }).click();
    const form = page.getByTestId("library-rename");
    await expect(form).toContainText("Type “Lantern Market” to delete it");
    await expect(form).toContainText("Git remote, S3 snapshots, and Drive folder are not touched");
    const del = form.getByRole("button", { name: "Delete universe" });
    await expect(form.getByRole("textbox")).toHaveValue("");
    await expect(del).toBeDisabled();
    await form.getByRole("textbox").fill("Lantern");
    await expect(del).toBeDisabled();
    await form.getByRole("textbox").fill("Lantern Market");
    await del.click();
    await expect(page.getByTestId("library-case-u2")).toHaveCount(0);
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await expect(page.getByTestId("library-case-u3")).toBeVisible();
  });

  test("deleting the open universe closes it and returns to the Library", async ({ page }) => {
    await page.getByTestId("library-case-u1").getByRole("button", { name: "The Wake", exact: true }).click();
    await expect(page.getByTestId("book-the-wake")).toBeVisible();
    await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
    await universeMenu(page, "u1");
    await page.getByRole("menuitem", { name: "Delete universe…" }).click();
    const form = page.getByTestId("library-rename");
    await form.getByRole("textbox").fill("Ember Sea");
    await form.getByRole("button", { name: "Delete universe" }).click();
    await expect(page.getByTestId("library-case-u1")).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Back to/ })).toHaveCount(0);
    await expect(page.getByRole("tablist", { name: "Workspace" })).toHaveCount(0);
    await expect(page.getByTestId("library-case-u2")).toBeVisible();
  });

  test("a universe open on another computer is refused with the lock message", async ({ page }) => {
    await page.evaluate(() => {
      window.__aaLockDelete = true;
    });
    await universeMenu(page, "u3");
    await page.getByRole("menuitem", { name: "Delete universe…" }).click();
    const form = page.getByTestId("library-rename");
    await form.getByRole("textbox").fill("Glass River");
    await form.getByRole("button", { name: "Delete universe" }).click();
    await expect(form.getByRole("alert")).toContainText("universe locked by desk");
    await expect(page.getByTestId("library-case-u3")).toBeVisible();
  });

  test("a refused delete of the open universe leaves the window as it was", async ({ page }) => {
    await page.getByTestId("library-case-u1").getByRole("button", { name: "The Wake", exact: true }).click();
    await expect(page.getByTestId("book-the-wake")).toBeVisible();
    await page.evaluate(() => {
      window.__aaRunBusyDelete = true;
    });
    await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
    await universeMenu(page, "u1");
    await page.getByRole("menuitem", { name: "Delete universe…" }).click();
    const form = page.getByTestId("library-rename");
    await form.getByRole("textbox").fill("Ember Sea");
    await form.getByRole("button", { name: "Delete universe" }).click();
    await expect(form.getByRole("alert")).toContainText("A check is still running.");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await page.getByRole("button", { name: /^Back to/ }).click();
    await expect(page.getByTestId("book-the-wake")).toBeVisible();
  });
});

async function openExisting(page: Page, address: string) {
  await page.getByRole("button", { name: "Open existing universe…" }).click();
  await page.getByLabel("Git address").fill(address);
  await page.getByRole("button", { name: "Open", exact: true }).click();
}

function setRemote(page: Page, key: string, value: unknown) {
  return page.evaluate(([name, next]) => Object.assign(window, { [name as string]: next }), [key, value]);
}

const HTTPS = "https://git.example/me/ember-sea.git";

test.describe("library: open an existing universe", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(installMockTauri);
  });

  test("an empty Library offers it, and success opens the universe", async ({ page }) => {
    await page.addInitScript(() => Object.assign(window, { __aaRecents: [] }));
    await page.goto("/");
    await expect(page.getByText("Already writing on another computer?")).toBeVisible();
    await page.getByRole("button", { name: "Open existing universe…" }).click();
    await expect(page.getByText("The address you use for Sync on your other computer.")).toBeVisible();
    await expect(page.getByRole("button", { name: "Open", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "Cancel" }).click();
    await openExisting(page, `  ${HTTPS}  `);
    await expect(page.locator(".menubar")).toContainText("Ember Sea");
    expect(await page.evaluate(() => (window as unknown as { __aaRemoteUrls: string[] }).__aaRemoteUrls)).toEqual([
      HTTPS,
    ]);
  });

  test("a download holds the rest of the Library", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await setRemote(page, "__aaHangRemote", true);
    await openExisting(page, HTTPS);
    await expect(page.getByRole("status")).toHaveText("Getting your universe…");
    await expect(page.getByLabel("Git address")).toBeDisabled();
    await expect(page.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await expect(page.locator(".cases")).toHaveAttribute("inert", "");
  });

  test("sign-in appears in the form and the address is kept", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await setRemote(page, "__aaRemoteError", { code: "need-auth", message: "sign in" });
    await openExisting(page, HTTPS);
    await expect(page.getByRole("alert")).toContainText("That server asks you to sign in.");
    await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "SSH", exact: true })).toHaveCount(0);
    await page.getByPlaceholder("username").fill("ada");
    await page.getByPlaceholder("password or token").fill("token");
    await page.getByRole("button", { name: "Save HTTPS credentials" }).click();
    await expect(page.getByLabel("Git address")).toHaveValue(HTTPS);
    await page.getByRole("button", { name: "Try again" }).click();
    await expect(page.locator(".menubar")).toContainText("Ember Sea");
  });

  test("a new SSH server is checked before it is trusted", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await setRemote(page, "__aaRemoteError", { code: "ssh-host-unknown", message: "unknown" });
    await setRemote(page, "__sshPending", {
      host: "backup.example",
      keyType: "ssh-ed25519",
      fingerprint: "SHA256:abcDEFfingerprint",
    });
    await openExisting(page, "git@backup.example:novels/ember-sea.git");
    await expect(page.getByRole("heading", { name: "SSH", exact: true })).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toHaveCount(0);
    const prompt = page.getByRole("alert").filter({ hasText: "New SSH server" });
    await expect(prompt).toContainText("SHA256:abcDEFfingerprint");
    await prompt.getByRole("button", { name: "Trust this server" }).click();
    await expect(page.getByText("Trusted backup.example. Choose Try again.")).toBeVisible();
  });

  for (const [code, message] of [
    ["already-here", '"Ember Sea" is already on this computer. Open it from the Library, then use Get latest.'],
    ["not-a-universe", "This remote does not hold an AuthorAssist universe."],
  ]) {
    test(`${code} says so and offers no sign-in`, async ({ page }) => {
      await page.goto("/");
      await expect(page.getByTestId("library-case-u1")).toBeVisible();
      await setRemote(page, "__aaRemoteError", { code, message });
      await openExisting(page, HTTPS);
      await expect(page.getByRole("alert")).toHaveText(message);
      await expect(page.getByRole("button", { name: "Try again" })).toHaveCount(0);
      await page.getByRole("button", { name: "Cancel" }).click();
      await expect(page.getByTestId("library-case-u1")).toBeVisible();
    });
  }

  test("a refused SSH key offers the key controls", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await setRemote(page, "__aaRemoteError", { code: "need-ssh-key", message: "no key" });
    await openExisting(page, "git@backup.example:novels/ember-sea.git");
    await expect(page.getByRole("heading", { name: "SSH", exact: true })).toBeVisible();
    await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toHaveCount(0);
  });

  test("another Git failure keeps sign-in one click away", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
    await setRemote(page, "__aaRemoteError", { code: "git", message: "git: repository not found" });
    await openExisting(page, HTTPS);
    await expect(page.getByRole("alert")).toContainText("Check the address and your sign-in.");
    await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toBeHidden();
    await page.getByRole("button", { name: "Sign-in settings" }).click();
    await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toBeVisible();
  });
});

const S3_READY = { configured: true, hasKeys: true, endpoint: "https://s3.example", bucket: "my-novels" };
const DRIVE_READY = { signedIn: true, pkceAvailable: true, email: "ada@example.com" };
const BACKUPS = [
  {
    key: "authorassist/01HZX",
    universeId: "01HZX",
    name: "The Salt Coast",
    latestSnapshotId: "20261220T181500Z",
    latestAt: "2026-12-20T18:15:00Z",
  },
  {
    key: "authorassist/01HZY",
    universeId: "01HZY",
    latestSnapshotId: "20260915T090000Z",
    latestAt: "2026-09-15T09:00:00Z",
  },
  {
    key: "authorassist/u2",
    universeId: "u2",
    name: "Lantern Market",
    latestSnapshotId: "20260802T150000Z",
    latestAt: "2026-08-02T15:00:00Z",
  },
];

async function openFrom(page: Page, source: "S3 backup" | "Google Drive backup") {
  await page.getByRole("button", { name: "Open existing universe…" }).click();
  await page.getByRole("radio", { name: source }).click();
}

test.describe("library: open a universe from a backup", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(installMockTauri);
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
  });

  test("S3 that is not set up asks for the settings, then lists", async ({ page }) => {
    await setRemote(page, "__aaBackups", BACKUPS);
    await openFrom(page, "S3 backup");
    await expect(page.getByText("Enter the same storage settings you use on the other computer.")).toBeVisible();
    await expect(page.getByRole("list", { name: "Backed-up universes" })).toHaveCount(0);
    await page.getByLabel("Endpoint").fill("https://s3.example");
    await page.getByLabel("Bucket").fill("my-novels");
    await page.getByLabel("Access key").fill("AKIA");
    await page.getByLabel("Secret").fill("shh");
    await page.getByRole("button", { name: "Save and look for backups" }).click();
    await expect(page.getByRole("list", { name: "Backed-up universes" }).getByRole("listitem")).toHaveCount(3);
    await expect(page.getByLabel("Secret")).toBeHidden();
  });

  test("several universes: names, a nameless one, and one already here", async ({ page }) => {
    await setRemote(page, "__aaS3", S3_READY);
    await setRemote(page, "__aaBackups", BACKUPS);
    await openFrom(page, "S3 backup");
    const rows = page.getByRole("list", { name: "Backed-up universes" }).getByRole("listitem");
    await expect(rows.nth(0)).toContainText("The Salt Coast");
    await expect(rows.nth(1)).toContainText("Universe backed up Sep 15, 2026");
    await expect(rows.nth(1)).toContainText("No name was saved with this older backup.");
    await expect(rows.nth(2)).toContainText("Already on this computer");
    await expect(rows.nth(2).getByRole("button")).toHaveCount(0);
    await expect(page.locator(".backup")).not.toContainText("01HZ");
    await page.getByRole("button", { name: "Open The Salt Coast" }).click();
    await expect(page.locator(".menubar")).toContainText("Ember Sea");
    expect(await page.evaluate(() => (window as unknown as { __aaBackupOpened: unknown }).__aaBackupOpened)).toEqual([
      "s3_open_universe",
      { key: "authorassist/01HZX", universeId: "01HZX" },
    ]);
  });

  test("the list and the download say they are working", async ({ page }) => {
    await setRemote(page, "__aaS3", S3_READY);
    await setRemote(page, "__aaHangList", true);
    await openFrom(page, "S3 backup");
    await expect(page.getByRole("status")).toHaveText("Looking for backups…");
    await setRemote(page, "__aaHangList", false);
    await setRemote(page, "__aaBackups", BACKUPS);
    await page.getByRole("radio", { name: "Git" }).click();
    await page.getByRole("radio", { name: "S3 backup" }).click();
    await setRemote(page, "__aaHangRemote", true);
    await page.getByRole("button", { name: "Open The Salt Coast" }).click();
    await expect(page.getByRole("status")).toHaveText("Getting your universe…");
    await expect(page.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await expect(page.getByRole("radio", { name: "Git" })).toBeDisabled();
    await expect(page.locator(".cases")).toHaveAttribute("inert", "");
  });

  test("no backups, then offline, then a retry", async ({ page }) => {
    await setRemote(page, "__aaS3", S3_READY);
    await openFrom(page, "S3 backup");
    await expect(page.getByRole("status")).toContainText("No backups found in bucket “my-novels”.");
    await setRemote(page, "__aaListError", { code: "s3", message: "s3: connection refused" });
    await page.getByRole("button", { name: "Refresh" }).click();
    await expect(page.getByRole("alert")).toContainText("Check your internet connection and the storage settings.");
    await page.getByRole("button", { name: "Storage settings" }).click();
    await expect(page.getByLabel("Bucket")).toHaveValue("my-novels");
    await setRemote(page, "__aaListError", null);
    await setRemote(page, "__aaBackups", BACKUPS);
    await page.getByRole("button", { name: "Refresh" }).click();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("listitem").first()).toContainText("The Salt Coast");
  });

  test("a universe added meanwhile is reported, and the list stays", async ({ page }) => {
    const message = '"The Salt Coast" is already on this computer. Open it from the Library.';
    await setRemote(page, "__aaDrive", DRIVE_READY);
    await setRemote(page, "__aaBackups", BACKUPS);
    await setRemote(page, "__aaRemoteError", { code: "already-here", message });
    await openFrom(page, "Google Drive backup");
    await page.getByRole("button", { name: "Open The Salt Coast" }).click();
    await expect(page.getByRole("alert")).toHaveText(message);
    await expect(page.getByRole("button", { name: "Open The Salt Coast" })).toBeEnabled();
  });

  test("Drive sign-in: waiting, cancelled, then signed in and signed out", async ({ page }) => {
    await setRemote(page, "__aaSignInError", { code: "denied", message: "Google sign-in was denied" });
    await openFrom(page, "Google Drive backup");
    const connect = page.getByRole("button", { name: "Connect Google Drive" });
    await connect.click();
    await expect(page.getByRole("alert")).toContainText("Google sign-in was not finished, so nothing changed.");
    await setRemote(page, "__aaSignInError", null);
    await setRemote(page, "__aaHangSignIn", true);
    await connect.click();
    await expect(page.getByRole("status")).toContainText("Waiting for you to finish signing in");
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Cancel" })).toBeEnabled();
    // Leaving and coming back starts over.
    await page.getByRole("radio", { name: "Git" }).click();
    await setRemote(page, "__aaHangSignIn", false);
    await page.getByRole("radio", { name: "Google Drive backup" }).click();
    await connect.click();
    await expect(page.getByText("Signed in as ada@example.com.")).toBeVisible();
    await expect(page.getByRole("status")).toContainText("No backups found in this Google account.");
    await page.getByRole("button", { name: "Sign out of Google" }).click();
    await expect(connect).toBeVisible();
  });

  test("a copy without Google sign-in says so", async ({ page }) => {
    await setRemote(page, "__aaDrive", { signedIn: false, pkceAvailable: false });
    await openFrom(page, "Google Drive backup");
    await expect(page.getByText("Google Drive sign-in is not set up in this copy")).toBeVisible();
    await expect(page.getByRole("button", { name: "Connect Google Drive" })).toHaveCount(0);
  });

  test("an expired Google sign-in asks to sign in again", async ({ page }) => {
    await setRemote(page, "__aaDrive", DRIVE_READY);
    await setRemote(page, "__aaListError", { code: "need-auth", message: "sign in" });
    await openFrom(page, "Google Drive backup");
    await expect(page.getByRole("alert")).toHaveText("Google asks you to sign in again.");
    await expect(page.getByRole("button", { name: "Connect Google Drive" })).toBeVisible();
  });
});

test("Settings → Backup still saves S3 settings and connects Drive", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=backup");
  await page.getByLabel("Endpoint").fill("https://s3.example");
  await page.getByLabel("Bucket").fill("my-novels");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("S3 settings saved.")).toBeVisible();
  await expect(page.getByLabel("Bucket")).toHaveValue("my-novels");
  await page.getByRole("button", { name: "Connect Google Drive" }).click();
  await expect(page.getByText("Connected as ada@example.com.")).toBeVisible();
});

function exportsSent(page: Page) {
  return page.evaluate(() => (window as unknown as { __aaExports?: unknown[] }).__aaExports ?? []);
}

async function exportCase(page: Page, id: string) {
  await page.getByTestId(`library-case-${id}`).getByRole("button", { name: "Universe actions" }).click();
  await page.getByRole("menuitem", { name: "Export universe…" }).click();
}

test.describe("library: a universe as a folder", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(installMockTauri);
    await page.goto("/");
    await expect(page.getByTestId("library-case-u1")).toBeVisible();
  });

  test("export says where the copy went", async ({ page }) => {
    await exportCase(page, "u2");
    await expect(page.getByRole("status")).toHaveText("Exported to /tmp/ember-export/ember-sea");
    expect(await exportsSent(page)).toEqual([{ id: "u2", dest: "/tmp/ember-export", replace: false }]);
  });

  test("an earlier export is replaced only after a yes", async ({ page }) => {
    await setRemote(page, "__aaExportError", { code: "export-exists", message: "there already" });
    page.once("dialog", (dialog) => void dialog.dismiss());
    await exportCase(page, "u2");
    await expect.poll(() => exportsSent(page)).toHaveLength(1);
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("status")).toHaveCount(0);

    let asked = "";
    page.once("dialog", (dialog) => {
      asked = dialog.message();
      void dialog.accept();
    });
    await exportCase(page, "u2");
    await expect(page.getByRole("status")).toContainText("Exported to");
    expect(asked).toContain("Replace it?");
    expect((await exportsSent(page)).at(-1)).toMatchObject({ replace: true });
  });

  test("a folder that is something else is left alone, and says so", async ({ page }) => {
    const message = "/tmp/x/ember-sea already exists and is not an earlier export of this universe.";
    await setRemote(page, "__aaExportError", { code: "export-dest-exists", message });
    await exportCase(page, "u2");
    await expect(page.getByTestId("library-case-u2").locator("..").getByRole("alert")).toHaveText(message);
  });

  test("open from a folder, after a wrong folder", async ({ page }) => {
    await page.getByRole("button", { name: "Open existing universe…" }).click();
    await page.getByRole("radio", { name: "Folder" }).click();
    await expect(page.getByText("AuthorAssist makes its own copy")).toBeVisible();
    await setRemote(page, "__aaRemoteError", {
      code: "not-a-universe",
      message: "That folder is not an exported universe.",
    });
    await page.getByRole("button", { name: "Choose folder…" }).click();
    await expect(page.getByRole("alert")).toHaveText("That folder is not an exported universe.");
    await setRemote(page, "__aaRemoteError", null);
    await page.getByRole("button", { name: "Choose folder…" }).click();
    await expect(page.locator(".menubar")).toContainText("Ember Sea");
    expect(
      await page.evaluate(() => (window as unknown as { __aaFolderOpened: unknown }).__aaFolderOpened),
    ).toEqual({ src: "/tmp/ember-export" });
  });
});

test("Android offers no folder export or open", async ({ browser }) => {
  const page = await browser.newPage({ userAgent: "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36" });
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  await page.getByTestId("library-case-u1").getByRole("button", { name: "Universe actions" }).click();
  await expect(page.getByRole("menuitem", { name: "Rename universe…" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Export universe…" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Open existing universe…" }).click();
  await expect(page.getByRole("radio", { name: "Git" })).toBeVisible();
  await expect(page.getByRole("radio", { name: "Folder" })).toHaveCount(0);
  await page.close();
});
