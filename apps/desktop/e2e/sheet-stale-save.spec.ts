import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { createCompendium, editorContent, openUniverse, switchWorkspace } from "./helpers";

/** #669: an open Compendium sheet never writes its fields over a newer version. */

type Sheet = { entry: { name: string; fields: Record<string, string>; image?: { rel?: string } }; nwd: string };
type Seam = {
  read: (id: string) => Sheet | null;
  change: (id: string, next: { fields?: Record<string, string>; text?: string; quiet?: boolean }) => void;
  put: (sheet: Sheet) => void;
  remove: (id: string) => void;
  hold: boolean;
  release: (() => void) | null;
  writes: number;
};
type Mocked = { __aaSheets: Seam };

const pane = (page: Page) => page.getByTestId("compendium-inspector");
const field = (page: Page, name: string) => pane(page).getByLabel(name, { exact: true });
const conflict = (page: Page) => page.getByTestId("sheet-conflict");

const disk = (page: Page) => page.evaluate(() => (window as unknown as Mocked).__aaSheets.read("test"));
const diskFields = async (page: Page) => (await disk(page))?.entry.fields;
const writes = (page: Page) => page.evaluate(() => (window as unknown as Mocked).__aaSheets.writes);
const change = (page: Page, next: { fields?: Record<string, string>; text?: string; quiet?: boolean }) =>
  page.evaluate((n) => (window as unknown as Mocked).__aaSheets.change("test", n), next);
const remove = (page: Page) => page.evaluate(() => (window as unknown as Mocked).__aaSheets.remove("test"));

const closeWindow = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { __emitTauri: (event: string, payload: unknown) => void }).__emitTauri(
      "tauri://close-requested",
      null,
    ),
  );
const kept = (page: Page) =>
  page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith("aa-unsaved-sheet:")).length);

/** A new window on the same machine: storage stays, the mock disk starts over. */
async function reopen(page: Page, before: () => Promise<unknown>) {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  await before();
  await page
    .getByRole("listitem")
    .filter({ hasText: "Ember Sea" })
    .getByRole("button", { name: "The Wake" })
    .click();
}

async function pickSheet(page: Page, name: string) {
  await page.getByTestId("compendium-outline").getByRole("treeitem", { name, exact: true }).click();
}

async function openSheet(page: Page) {
  await page.addInitScript(() => localStorage.setItem("aa-e2e-inbox", "compendium"));
  await openUniverse(page);
  await switchWorkspace(page, "Compendium");
  await pickSheet(page, "test");
  await expect(pane(page).getByLabel("Name")).toHaveValue("test");
}

async function acceptRow(page: Page, summary: string) {
  await page.getByRole("button", { name: /^Inbox/ }).click();
  const row = page.getByTestId("inbox-dock").getByRole("listitem").filter({ hasText: summary });
  await row.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(row.getByRole("button", { name: "Accept", exact: true })).toHaveCount(0);
}

test.beforeEach(async ({ page }) => {
  await openSheet(page);
});

test.describe("no unsaved edits", () => {
  test("Accept shows in the open sheet, and a later edit keeps it", async ({ page }) => {
    await acceptRow(page, "Set the role");
    await expect(field(page, "role")).toHaveValue("navigator");
    await expect(conflict(page)).toHaveCount(0);
    await field(page, "appearance").fill("tall");
    await expect.poll(() => diskFields(page)).toMatchObject({ role: "navigator", appearance: "tall" });
    await expect(conflict(page)).toHaveCount(0);
  });

  test("a debounce left over from an undone edit does not write the old copy", async ({ page }) => {
    await page.clock.install();
    await field(page, "appearance").fill("tall");
    await field(page, "appearance").fill("");
    await change(page, { fields: { role: "navigator" } });
    await expect(field(page, "role")).toHaveValue("navigator");
    await page.clock.fastForward(5000);
    expect(await writes(page)).toBe(0);
    expect(await diskFields(page)).toMatchObject({ role: "navigator" });
  });

  test("a deleted page closes", async ({ page }) => {
    await remove(page);
    await expect(pane(page)).toHaveCount(0);
    await expect(page.getByTestId("empty-page")).toBeVisible();
    await expect(page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true })).toHaveCount(0);
  });
});

test.describe("unsaved edits", () => {
  test("Use the disk version drops them", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await acceptRow(page, "Set the role");
    await expect(conflict(page)).toHaveText("This document changed on disk while you had unsaved edits.");
    await expect(field(page, "appearance")).toHaveValue("tall");
    await page.getByTestId("sheet-use-disk").click();
    await expect(conflict(page)).toHaveCount(0);
    await expect(field(page, "role")).toHaveValue("navigator");
    await expect(field(page, "appearance")).toHaveValue("");
    expect(await writes(page)).toBe(0);
  });

  test("Keep my edits writes them, and nothing is written before that", async ({ page }) => {
    await page.clock.install();
    await field(page, "appearance").fill("tall");
    await change(page, { fields: { appearance: "short", role: "navigator" } });
    await expect(conflict(page)).toBeVisible();
    await field(page, "appearance").fill("very tall");
    await page.clock.fastForward(5000);
    expect(await writes(page)).toBe(0);
    await page.getByTestId("sheet-keep-mine").click();
    await expect(conflict(page)).toHaveCount(0);
    expect(await diskFields(page)).toMatchObject({ appearance: "very tall", role: "" });
    await expect(pane(page).getByText("Unsaved")).toHaveCount(0);
  });

  test("Keep my edits does not write over a version newer than the notice", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await change(page, { fields: { role: "navigator" } });
    await expect(conflict(page)).toBeVisible();
    await change(page, { fields: { role: "captain" }, quiet: true });
    await page.getByTestId("sheet-keep-mine").click();
    await expect(conflict(page)).toHaveText("This document changed on disk again while you had unsaved edits.");
    expect(await diskFields(page)).toMatchObject({ role: "captain", appearance: "" });
    await page.getByTestId("sheet-keep-mine").click();
    await expect(conflict(page)).toHaveCount(0);
    expect(await diskFields(page)).toMatchObject({ role: "", appearance: "tall" });
  });

  test("a save Rust refuses asks, even when no event named the change", async ({ page }) => {
    await change(page, { fields: { role: "navigator" }, quiet: true });
    await field(page, "appearance").fill("tall");
    await expect(conflict(page)).toBeVisible();
    expect(await diskFields(page)).toMatchObject({ role: "navigator", appearance: "" });
  });

  test("Undo of the outside change clears the choice and saves the edits", async ({ page }) => {
    const before = await disk(page);
    await field(page, "appearance").fill("tall");
    await change(page, { fields: { role: "navigator" } });
    await expect(conflict(page)).toBeVisible();
    await page.evaluate((s) => (window as unknown as Mocked).__aaSheets.put(s!), before);
    await expect(conflict(page)).toHaveCount(0);
    await expect.poll(() => diskFields(page)).toMatchObject({ role: "", appearance: "tall" });
  });

  test("Accept all keeps them", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    await field(page, "appearance").fill("tall");
    await page.getByTestId("inbox-dock").getByRole("button", { name: "Accept all remaining" }).click();
    // The queue's last record deletes the page.
    await expect(page.getByTestId("sheet-deleted")).toBeVisible();
    await expect(field(page, "appearance")).toHaveValue("tall");
  });
});

test.describe("the sheet's own save", () => {
  test("does not ask about itself", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await expect.poll(() => writes(page)).toBe(1);
    await expect(pane(page).getByText("Unsaved")).toHaveCount(0);
    await field(page, "role").fill("captain");
    await expect.poll(() => writes(page)).toBe(2);
    await expect(conflict(page)).toHaveCount(0);
    expect(await diskFields(page)).toMatchObject({ appearance: "tall", role: "captain" });
  });

  test("edits typed while a save is in flight are saved next, with no choice", async ({ page }) => {
    await page.evaluate(() => ((window as unknown as Mocked).__aaSheets.hold = true));
    await field(page, "appearance").fill("tall");
    await page.waitForFunction(() => (window as unknown as Mocked).__aaSheets.release !== null);
    await field(page, "role").fill("captain");
    await page.evaluate(() => (window as unknown as Mocked).__aaSheets.release?.());
    await expect.poll(() => diskFields(page)).toMatchObject({ appearance: "tall", role: "captain" });
    await expect(conflict(page)).toHaveCount(0);
  });

  test("a change that lands while a save is in flight asks", async ({ page }) => {
    await page.evaluate(() => ((window as unknown as Mocked).__aaSheets.hold = true));
    await field(page, "appearance").fill("tall");
    await page.waitForFunction(() => (window as unknown as Mocked).__aaSheets.release !== null);
    await change(page, { fields: { role: "navigator" } });
    await page.evaluate(() => (window as unknown as Mocked).__aaSheets.release?.());
    await expect(conflict(page)).toBeVisible();
    expect(await diskFields(page)).toMatchObject({ appearance: "", role: "navigator" });
  });

  test("a portrait keeps the fields typed just before it", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await pane(page).getByRole("button", { name: "Add image…" }).click();
    await expect(pane(page).getByText("compendium/characters/test.png")).toBeVisible();
    expect(await disk(page)).toMatchObject({
      entry: { fields: { appearance: "tall" }, image: { rel: "compendium/characters/test.png" } },
    });
    await expect(conflict(page)).toHaveCount(0);
  });
});

test.describe("fields and page text", () => {
  test("a field save leaves newer page text alone", async ({ page }) => {
    await change(page, { text: "# test\n\nNewer text.\n", quiet: true });
    await field(page, "appearance").fill("tall");
    await expect.poll(() => diskFields(page)).toMatchObject({ appearance: "tall" });
    expect((await disk(page))?.nwd).toBe("# test\n\nNewer text.\n");
  });

  test("a page text save leaves newer fields alone", async ({ page }) => {
    await change(page, { fields: { role: "navigator" }, quiet: true });
    await editorContent(page).click();
    await page.keyboard.type("Typed.");
    await expect.poll(async () => (await disk(page))?.nwd).toContain("Typed.");
    expect(await diskFields(page)).toMatchObject({ role: "navigator" });
    await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
  });
});

test.describe("a deleted page with unsaved edits", () => {
  test.beforeEach(async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await acceptRow(page, "Delete test");
    await expect(page.getByTestId("sheet-deleted")).toBeVisible();
    await expect(field(page, "appearance")).toHaveValue("tall");
  });

  test("Recreate the page brings back the fields and the text", async ({ page }) => {
    await page.getByTestId("sheet-recreate").click();
    await expect(page.getByTestId("sheet-deleted")).toHaveCount(0);
    const back = await disk(page);
    expect(back?.entry.fields).toMatchObject({ appearance: "tall" });
    expect(back?.nwd).toContain("# test");
    await expect(page.locator("p.error")).toHaveCount(0);
    await expect(page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true })).toBeVisible();
    // Both halves save again.
    await field(page, "role").fill("captain");
    await editorContent(page).click();
    await page.keyboard.type("Typed.");
    await expect.poll(() => diskFields(page)).toMatchObject({ role: "captain" });
    await expect.poll(async () => (await disk(page))?.nwd).toContain("Typed.");
    await expect(conflict(page)).toHaveCount(0);
  });

  test("Discard my edits closes the sheet", async ({ page }) => {
    await page.getByTestId("sheet-discard").click();
    await expect(pane(page)).toHaveCount(0);
    expect(await disk(page)).toBeNull();
    await expect(page.getByTestId("window-error")).toHaveCount(0);
  });
});

test.describe("leaving the sheet", () => {
  test("another sheet waits for the save", async ({ page }) => {
    await createCompendium(page, "Character", "Mara Sen");
    await expect(pane(page).getByLabel("Name")).toHaveValue("Mara Sen");
    await pickSheet(page, "test");
    await expect(pane(page).getByLabel("Name")).toHaveValue("test");
    await field(page, "appearance").fill("tall");
    await pickSheet(page, "Mara Sen");
    await expect(pane(page).getByLabel("Name")).toHaveValue("Mara Sen");
    expect(await diskFields(page)).toMatchObject({ appearance: "tall" });
  });

  test("a pending choice keeps the sheet open, across workspaces too", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await change(page, { fields: { role: "navigator" } });
    await expect(conflict(page)).toBeVisible();
    await createCompendium(page, "Character", "Mara Sen");
    await expect(page.getByTestId("window-error")).toContainText("“test” has unsaved edits.");
    await expect(pane(page).getByLabel("Name")).toHaveValue("test");
    await switchWorkspace(page, "Editor");
    await expect(pane(page)).toBeHidden();
    await switchWorkspace(page, "Compendium");
    await expect(conflict(page)).toBeVisible();
    await expect(field(page, "appearance")).toHaveValue("tall");
    await page.getByTestId("sheet-keep-mine").click();
    await expect(page.getByTestId("window-error")).toHaveCount(0);
    await pickSheet(page, "Mara Sen");
    await expect(pane(page).getByLabel("Name")).toHaveValue("Mara Sen");
  });

  test("sending a chat message saves the fields first", async ({ page }) => {
    await page.getByTestId("assistant-rail").getByRole("button", { name: "Show assistant" }).click();
    const chat = page.getByTestId("story-chat");
    await chat.getByTestId("story-start").click();
    await chat.getByTestId("story-composer").fill("Is this enough?");
    await expect(chat.getByTestId("story-send")).toBeEnabled();
    await page.clock.install();
    await field(page, "appearance").fill("tall");
    expect(await writes(page)).toBe(0);
    await chat.getByTestId("story-send").click();
    await expect.poll(() => diskFields(page)).toMatchObject({ appearance: "tall" });
  });

  test("closing the window saves the fields", async ({ page }) => {
    await page.clock.install();
    await field(page, "appearance").fill("tall");
    await closeWindow(page);
    await expect.poll(() => diskFields(page)).toMatchObject({ appearance: "tall" });
    await expect.poll(() => kept(page)).toBe(0);
  });

  test("closing the window during a choice keeps the fields for the next open", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await change(page, { fields: { role: "navigator" } });
    await expect(conflict(page)).toBeVisible();
    await closeWindow(page);
    await expect.poll(() => kept(page)).toBe(1);

    // The next window: the mock starts over, so make the outside change again.
    await reopen(page, () => change(page, { fields: { role: "navigator" }, quiet: true }));
    await expect(conflict(page)).toBeVisible();
    await expect(field(page, "appearance")).toHaveValue("tall");
    expect(await diskFields(page)).toMatchObject({ appearance: "", role: "navigator" });
    expect(await kept(page)).toBe(0);
    await page.getByTestId("sheet-keep-mine").click();
    await expect.poll(() => diskFields(page)).toMatchObject({ appearance: "tall" });
  });

  test("a deleted page can be recreated after the window closed", async ({ page }) => {
    await field(page, "appearance").fill("tall");
    await remove(page);
    await expect(page.getByTestId("sheet-deleted")).toBeVisible();
    await closeWindow(page);
    await expect.poll(() => kept(page)).toBe(1);
    await reopen(page, () => remove(page));
    await expect(page.getByTestId("sheet-deleted")).toBeVisible();
    await expect(field(page, "appearance")).toHaveValue("tall");
    await page.getByTestId("sheet-recreate").click();
    await expect(editorContent(page)).toContainText("test");
    expect((await disk(page))?.nwd).toContain("# test");
    expect(await diskFields(page)).toMatchObject({ appearance: "tall" });
    await expect(page.locator("p.error")).toHaveCount(0);
  });
});
