import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { chooseOption, editorContent, openUniverse, switchWorkspace } from "./helpers";

/** #414: a Compendium change an agent applied at Act, in Activity and in the open page. */

type Act = {
  id: string;
  name?: string;
  fields?: Record<string, string>;
  text?: string;
  summary: string;
  keeps?: { bookId: string; name: string }[];
};
type Seam = {
  act: (change: Act) => string;
  change: (id: string, next: { fields?: Record<string, string> }) => void;
  read: (id: string) => { entry: { fields: Record<string, string> }; nwd: string } | null;
};
type Mocked = { __aaSheets: Seam; __aaAgentChange?: Act };

const act = (page: Page, change: Act) =>
  page.evaluate((c) => void (window as unknown as Mocked).__aaSheets.act(c), change);
const disk = (page: Page) => page.evaluate(() => (window as unknown as Mocked).__aaSheets.read("test"));
const sheet = (page: Page) => page.getByTestId("compendium-inspector");
const field = (page: Page, name: string) => sheet(page).getByLabel(name, { exact: true });
const rows = (page: Page) => page.getByTestId("agent-activity-row");
const role: Act = { id: "test", fields: { role: "navigator" }, summary: "Set the role of test" };

async function openActivity(page: Page) {
  await page.getByTestId("assistant-rail").getByRole("button", { name: "Show assistant" }).click();
  await page.getByTestId("assistant-tab-activity").click();
}

async function openSheet(page: Page) {
  await switchWorkspace(page, "Compendium");
  await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
  await expect(sheet(page).getByLabel("Name")).toHaveValue("test");
}

test.beforeEach(async ({ page }) => {
  await openUniverse(page);
});

test("an open page follows the change and its Undo", async ({ page }) => {
  await openSheet(page);
  const before = await disk(page);
  await openActivity(page);
  await act(page, { ...role, text: "# test\n\nShe reads the tide.\n" });
  await expect(field(page, "role")).toHaveValue("navigator");
  await expect(editorContent(page)).toContainText("She reads the tide.");
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText("Changed test");
  await expect(rows(page)).toContainText("Panel · Notes · Compendium");
  await page.getByTestId("agent-activity-undo").click();
  await expect(rows(page)).toContainText("Undone");
  await expect(field(page, "role")).toHaveValue("");
  await expect(editorContent(page)).not.toContainText("She reads the tide.");
  await expect(page.getByTestId("sheet-conflict")).toHaveCount(0);
  await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
  expect((await disk(page))?.nwd).toBe(before?.nwd);
});

test("unsaved fields get a choice when an agent changes the page", async ({ page }) => {
  await openSheet(page);
  await field(page, "appearance").fill("tall");
  await act(page, role);
  await expect(page.getByTestId("sheet-conflict")).toBeVisible();
  await expect(field(page, "appearance")).toHaveValue("tall");
  expect((await disk(page))?.entry.fields).toMatchObject({ role: "navigator", appearance: "" });
});

test("unsaved fields stay through Undo", async ({ page }) => {
  await openSheet(page);
  await openActivity(page);
  await act(page, role);
  await expect(field(page, "role")).toHaveValue("navigator");
  await page.clock.install();
  await field(page, "appearance").fill("tall");
  await page.getByTestId("agent-activity-undo").click();
  await expect(page.getByTestId("sheet-conflict")).toBeVisible();
  await expect(field(page, "appearance")).toHaveValue("tall");
});

test("unsaved page text gets a choice, on the change and on Undo", async ({ page }) => {
  await openSheet(page);
  await openActivity(page);
  await page.clock.install();
  await editorContent(page).click();
  await page.keyboard.type("Mine.");
  await act(page, { id: "test", text: "# test\n\nTheirs.\n", summary: "Rewrite test" });
  await expect(page.getByTestId("editor-conflict")).toBeVisible();
  await expect(editorContent(page)).toContainText("Mine.");
  await page.getByTestId("editor-use-disk").click();
  await expect(editorContent(page)).toContainText("Theirs.");
  await editorContent(page).click();
  await page.keyboard.type("Again.");
  await page.getByTestId("agent-activity-undo").click();
  await expect(page.getByTestId("editor-conflict")).toBeVisible();
  await expect(editorContent(page)).toContainText("Again.");
});

test("a refused Undo says why in its row and can be tried again", async ({ page }) => {
  await openActivity(page);
  await act(page, role);
  await page.evaluate(() => (window as unknown as Mocked).__aaSheets.change("test", { fields: { role: "captain" } }));
  await page.getByTestId("agent-activity-undo").click();
  await expect(page.getByTestId("agent-activity-refused")).toHaveText(
    "“test” was changed after this, so nothing was undone. Undo the later change first, or edit the page by hand.",
  );
  await expect(page.getByTestId("window-error")).toHaveCount(0);
  await page.evaluate(() => (window as unknown as Mocked).__aaSheets.change("test", { fields: { role: "navigator" } }));
  await page.getByTestId("agent-activity-undo").click();
  await expect(page.getByTestId("agent-activity-refused")).toHaveCount(0);
  await expect(rows(page)).toContainText("Undone");
});

test("a new page is a link until Undo, which names the note it kept", async ({ page }) => {
  await openActivity(page);
  await act(page, {
    id: "ines-vale",
    name: "Ines Vale",
    summary: "Add Ines Vale",
    keeps: [{ bookId: "the-wake", name: "Ines Vale" }],
  });
  await expect(rows(page)).toContainText("Created Ines Vale");
  await rows(page).getByRole("button", { name: "Ines Vale", exact: true }).click();
  await expect(sheet(page).getByLabel("Name")).toHaveValue("Ines Vale");
  await page.getByTestId("agent-activity-undo").click();
  await expect(page.getByTestId("agent-activity-kept")).toHaveText(
    "Kept the note “Ines Vale” in The Wake because you edited it.",
  );
  await expect(rows(page).getByRole("button", { name: "Ines Vale", exact: true })).toHaveCount(0);
  await expect(sheet(page)).toHaveCount(0);
});

test("a chat message at Apply says so and leads to Activity", async ({ page }) => {
  await page.evaluate(async (change) => {
    const w = window as unknown as Mocked & {
      __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> };
    };
    w.__aaAgentChange = change;
    await w.__TAURI_INTERNALS__.invoke("agent_grants_set", {
      surface: "panel",
      store: { application: { Compendium: "act" }, universes: {}, books: {} },
    });
  }, role);
  await switchWorkspace(page, "Story chat");
  const chat = page.getByTestId("story-chat");
  await chat.getByTestId("story-new").click();
  const level = chat.getByTestId("story-compendium-level");
  await chooseOption(level, "act");
  await expect(level).toHaveText("Apply Compendium changes");
  await chat.getByTestId("story-composer").fill("Make test the navigator.");
  await chat.getByTestId("story-send").click();
  await expect(chat.getByTestId("story-applied")).toHaveText("Applied 1 change.");
  await expect(chat.getByText("in the Inbox")).toHaveCount(0);
  await chat.getByTestId("story-show-activity").click();
  await expect(rows(page)).toContainText("Set the role of test");
});
