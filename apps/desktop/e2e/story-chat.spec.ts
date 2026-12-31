import { expect, test } from "./fixtures";
import type { Locator, Page } from "@playwright/test";
import { chooseOption, editorContent, openContext, openUniverse, switchWorkspace } from "./helpers";

/** Add an item to this chat's context through the search box. */
async function add(page: Page, chat: Locator, name: string) {
  const search = chat.getByTestId("story-context-search");
  await search.fill(name.split(" · ").pop() ?? name);
  await page.getByRole("option", { name, exact: true }).click();
  await search.fill("");
  await search.press("Escape");
  await expect(page.getByRole("option", { name, exact: true })).toHaveCount(0);
}

/** One row of the context tree. */
function row(chat: Locator, name: string): Locator {
  return chat.getByTestId("story-context-tree").getByRole("treeitem", { name, exact: true });
}

/** Tick or untick a tree row's own checkbox. */
async function tick(chat: Locator, name: string) {
  await row(chat, name).locator('[data-slot="tree-checkbox"]').first().click();
}

/** Change the panel's settings, as the Settings window does. */
async function setPermissions(page: Page, permissions: Record<string, unknown>) {
  await page.evaluate(async (permissions) => {
    const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } })
      .__TAURI_INTERNALS__.invoke;
    await invoke("agent_grants_set", { surface: "panel", store: { application: {}, universes: {}, books: {}, ...permissions } });
  }, permissions);
}

/** Send a message and return the levels it carried. */
async function sentLevels(page: Page, chat: Locator, text: string) {
  await chat.getByTestId("story-composer").fill(text);
  await chat.getByTestId("story-send").click();
  const last = () =>
    page.evaluate(
      () => (window as unknown as { __AA_LAST_STORY_SEND__?: { text: string; levels: unknown } }).__AA_LAST_STORY_SEND__,
    );
  await expect.poll(async () => (await last())?.text).toBe(text);
  await expect(chat.getByTestId("story-stop")).toHaveCount(0);
  return (await last())?.levels;
}

test.describe("Story chat", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("attach a work and see its size in the context budget", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await expect(chat).toBeVisible();
    await add(page, chat, "The Wake");
    const att = chat.getByTestId("story-attachment");
    await expect(att).toHaveCount(1);
    await expect(att).toContainText("Book");
    await expect(att).toContainText("The Wake");
    await expect(att).toContainText("words");
    const budget = chat.getByTestId("story-budget");
    await expect(budget.getByTestId("story-report-entry")).toContainText("Included");
    await expect(budget).toContainText("kept for the answer");
    // A chapter uses the work's own level label.
    await add(page, chat, "Chapter · Chapter 1");
    await expect(att).toHaveCount(2);
    await expect(att.nth(1)).toContainText("Chapter");
    await att.nth(1).getByRole("button", { name: /^Remove/ }).click();
    await expect(att).toHaveCount(1);
  });

  test("context is a multi-select kept per chat", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    const att = chat.getByTestId("story-attachment");
    const chips = chat.getByTestId("story-context-chip");
    // Tick the work in the tree: one attachment, shown as a chip.
    await tick(chat, "The Wake");
    await expect(att).toHaveCount(1);
    await expect(chips).toHaveCount(1);
    await expect(row(chat, "The Wake")).toHaveAttribute("aria-checked", "true");
    // Search adds more without leaving the box.
    await add(page, chat, "Chapter · Chapter 1");
    await add(page, chat, "Scene · Harbor night");
    await expect(att).toHaveCount(3);
    await expect(chips).toHaveCount(3);
    await expect(chat.getByTestId("story-context-picker")).toContainText("3 items in this chat");
    // The tree follows the search, and a ticked work marks what it already holds.
    await expect(row(chat, "Chapter 1")).toHaveAttribute("aria-checked", "true");
    await expect(row(chat, "Chapter 1")).toHaveClass(/covered/);
    await expect(row(chat, "Chapter 1")).toHaveAttribute("title", "Already in this chat with The Wake");
    // Unticking in the tree removes it; a chip's × removes too.
    await tick(chat, "Chapter 1");
    await expect(att).toHaveCount(2);
    await chat.getByRole("button", { name: "Remove Scene · Harbor night", exact: true }).first().click();
    await expect(att).toHaveCount(1);
    // A new chat starts with its own, empty context.
    await chat.getByRole("button", { name: "New chat", exact: true }).click();
    await expect(att).toHaveCount(0);
    await expect(chips).toHaveCount(0);
    await expect(row(chat, "The Wake")).toHaveAttribute("aria-checked", "false");
    await tick(chat, "The Wake");
    await expect(att).toHaveCount(1);
    await chat.getByRole("button", { name: "Clear", exact: true }).click();
    await expect(att).toHaveCount(0);
  });

  test("a pinned attachment that does not fit blocks the send", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await add(page, chat, "The Wake");
    await page.evaluate(() => {
      (window as unknown as { __aaStoryBudget: number }).__aaStoryBudget = 60;
    });
    await chat.getByTestId("story-pin").click();
    await expect(chat.getByTestId("story-pin")).toHaveAttribute("aria-pressed", "true");
    await chat.getByTestId("story-composer").fill("How is the pacing?");
    const blocked = chat.getByTestId("story-blocked");
    await expect(blocked).toContainText("pinned and does not fit");
    await expect(chat.getByTestId("story-send")).toBeDisabled();
    await expect(chat.getByTestId("story-report-entry").first()).toContainText("Left out");

    // Unpinned, the same work is left out and the send goes through.
    await chat.getByTestId("story-pin").click();
    await expect(blocked).toHaveCount(0);
    await expect(chat.getByTestId("story-report-entry").first()).toContainText("over the context budget");
    await expect(chat.getByTestId("story-send")).toBeEnabled();
  });

  test("a two-turn thread keeps each turn's report", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await add(page, chat, "Scene · Harbor night");
    await chat.getByTestId("story-composer").fill("Does the tide scene land?");
    await chat.getByTestId("story-send").click();
    const turns = chat.getByTestId("story-turn");
    await expect(turns).toHaveCount(2);
    await expect(turns.nth(0)).toHaveAttribute("data-role", "writer");
    await expect(turns.nth(1)).toContainText("Editor note 1");
    await expect(chat.getByTestId("story-budget")).toContainText("What that answer read");

    await chat.getByTestId("story-composer").fill("And the ending?");
    await chat.getByTestId("story-send").click();
    await expect(turns).toHaveCount(4);
    await expect(turns.nth(3)).toContainText("Editor note 2");
    await turns.nth(1).getByTestId("story-turn-report").click();
    await expect(chat.getByTestId("story-report-entry")).toContainText("Harbor night");
    // No accept, reject, or rewrite in the pane.
    await expect(chat.getByRole("button", { name: /accept|reject|rewrite/i })).toHaveCount(0);
  });

  test("a chat only talks until the writer lets the message queue Compendium changes", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await chat.getByTestId("story-new").click();
    const level = chat.getByRole("combobox", { name: "Compendium for this message" });
    await expect(level).toHaveText("Talk only");
    expect(await sentLevels(page, chat, "Who is Mara?")).toEqual({ Compendium: "read" });

    // From the keyboard: open, move to the next level, choose it.
    await level.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("option")).toHaveText(["Talk only", "Queue Compendium changes"]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(level).toHaveText("Queue Compendium changes");
    await expect(level).toBeFocused();
    expect(await sentLevels(page, chat, "Add Mara.")).toEqual({ Compendium: "propose" });

    // The next new chat starts at Talk only again; a Workshop starts at Queue.
    await chat.getByTestId("story-new").click();
    await expect(level).toHaveText("Talk only");
    await chat.getByTestId("story-new-workshop").click();
    await expect(level).toHaveText("Queue Compendium changes");
  });

  for (const setting of ["read", "off"]) {
    test(`with the Compendium at ${setting} in Settings, no message can queue a change`, async ({ page }) => {
      await setPermissions(page, { application: { Compendium: setting } });
      await switchWorkspace(page, "Story chat");
      const chat = page.getByTestId("story-chat");
      await chat.getByTestId("story-new-workshop").click();
      const note = chat.getByTestId("story-compendium-level");
      await expect(note).toHaveText("Compendium changes are off in Settings → Agent permissions.");
      await expect(chat.getByRole("combobox", { name: "Compendium for this message" })).toHaveCount(0);
      expect(await sentLevels(page, chat, "Add Mara.")).toEqual({ Compendium: setting });
      await note.getByRole("button", { name: "Settings → Agent permissions" }).click();
      await expect(page.getByRole("heading", { name: "Agent permissions", exact: true })).toBeVisible();
    });
  }

  test("a switch drops when its setting is lowered while the chat is open", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await chat.getByTestId("story-new").click();
    const level = chat.getByTestId("story-compendium-level");
    await chooseOption(level, "propose");
    await setPermissions(page, { application: { Compendium: "read" } });
    await expect(level).toContainText("Compendium changes are off in");
    expect(await sentLevels(page, chat, "Add Mara.")).toEqual({ Compendium: "read" });
  });

  test("switching chats mid-reply keeps the reply in its own chat", async ({ page }) => {
    await page.evaluate(() => {
      (window as unknown as { __aaStoryDelay?: number }).__aaStoryDelay = 6000;
    });
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await chat.getByTestId("story-new").click();
    const title = chat.getByRole("textbox", { name: "Chat title" });
    await title.fill("Chat A");
    await title.press("Enter");
    await expect(chat.getByRole("button", { name: /Chat A/ })).toBeVisible();
    await chat.getByTestId("story-composer").fill("Does the tide scene land?");
    await chat.getByTestId("story-send").click();
    await expect(chat.getByTestId("story-stop")).toBeVisible();

    // Chat B while A's reply runs: no live bubble, Send waits for A.
    await chat.getByTestId("story-new").click();
    await expect(title).toHaveValue("Story chat");
    await expect(chat.getByTestId("story-busy-elsewhere")).toBeVisible();
    await expect(chat.getByTestId("story-stop")).toHaveCount(0);
    await expect(chat.locator(".turn.live")).toHaveCount(0);
    // A's message does not follow the writer into B.
    await expect(chat.getByTestId("story-composer")).toHaveValue("");
    await chat.getByTestId("story-composer").fill("Another question");
    await expect(chat.getByTestId("story-send")).toBeDisabled();

    // A's reply ends while B is shown; B can send again and stays empty.
    await expect(chat.getByTestId("story-busy-elsewhere")).toHaveCount(0, { timeout: 15000 });
    await expect(chat.getByTestId("story-send")).toBeEnabled();
    await expect(chat.getByTestId("story-turn")).toHaveCount(0);

    await chat.getByRole("button", { name: /Chat A/ }).click();
    await expect(title).toHaveValue("Chat A");
    const turns = chat.getByTestId("story-turn");
    await expect(turns).toHaveCount(2);
    await expect(turns.nth(1)).toContainText("Editor note 1");
    // Each chat keeps its own composer: B's draft stays with B.
    await expect(chat.getByTestId("story-composer")).toHaveValue("");
    await chat.getByRole("button", { name: /^Story chat/ }).click();
    await expect(title).toHaveValue("Story chat");
    await expect(chat.getByTestId("story-composer")).toHaveValue("Another question");
  });

  test("chat about this scene starts a chat with the scene pinned", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await page.getByRole("button", { name: "Tools", exact: true }).click();
    await page.getByRole("menuitem", { name: "Chat about this scene" }).click();
    const chat = page.getByTestId("story-chat");
    await expect(chat).toBeVisible();
    await openContext(chat);
    const att = chat.getByTestId("story-attachment");
    await expect(att).toHaveCount(1);
    await expect(att).toContainText("Harbor night");
    await expect(chat.getByTestId("story-pin")).toHaveAttribute("aria-pressed", "true");
    // The docked header names the session; the title field is in the Chat view.
    await expect(chat.getByTestId("story-session-select")).toContainText("About Harbor night");
  });

  test("text pasted from the chat is attributed to the chat", async ({ page }) => {
    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await add(page, chat, "Scene · Harbor night");
    await chat.getByTestId("story-composer").fill("Any note?");
    await chat.getByTestId("story-send").click();
    await expect(chat.getByTestId("story-turn")).toHaveCount(2);
    await chat.getByTestId("story-turn").nth(1).getByRole("button", { name: "Copy" }).click();

    await switchWorkspace(page, "Editor");
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const content = editorContent(page);
    await content.click();
    await page.keyboard.press("ControlOrMeta+End");
    const answer = "Editor note 1: the tide scene earns its ending.";
    await page.evaluate((text) => {
      const target = document.querySelector(".cm-content:not([hidden])") as HTMLElement;
      const data = new DataTransfer();
      data.setData("text/plain", text);
      target.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, answer);
    await expect(content).toContainText("earns its ending");
    await expect
      .poll(async () =>
        page.evaluate(() => JSON.stringify((window as unknown as { __AA_ATTR_CHANGES__?: unknown }).__AA_ATTR_CHANGES__ ?? [])),
      )
      .toContain("story-chat");
  });
});
