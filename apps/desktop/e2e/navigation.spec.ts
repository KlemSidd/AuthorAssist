import { expect, test } from "./fixtures";
import { type Locator, type Page } from "@playwright/test";
import { editorContent, openUniverse, switchWorkspace } from "./helpers";

const WORKSPACES = ["Editor", "Compendium", "Story chat"] as const;

/** The workspace tab is fully on screen and is what a click there hits. */
async function expectTabHit(page: Page, name: string) {
  const tab = page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name, exact: true });
  await expect(tab).toBeVisible();
  const box = await tab.boundingBox();
  expect(box, name).not.toBeNull();
  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(viewport!.width + 1);
  expect(box!.y + box!.height).toBeLessThanOrEqual(viewport!.height + 1);
  const hit = await page.evaluate(({ x, y }) => {
    const el = document.elementFromPoint(x, y);
    return el?.closest("[role='tab']")?.textContent?.replace(/\s+/g, " ").trim() ?? "";
  }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 });
  expect(hit).toContain(name);
  return box!;
}

/** The chat view stays inside the window. A tall thread list scrolls in its rail. */
async function expectChatContained(page: Page) {
  const status = page.locator("footer.status");
  await expect(status).toBeVisible();
  const statusBox = await status.boundingBox();
  const viewport = page.viewportSize();
  expect(statusBox).not.toBeNull();
  expect(viewport).not.toBeNull();
  expect(statusBox!.y).toBeLessThan(viewport!.height);
  expect(statusBox!.y + statusBox!.height).toBeGreaterThan(viewport!.height - 8);

  const metrics = await page.evaluate(() => {
    const root = document.documentElement;
    const story = document.querySelector("[data-testid='story-chat']");
    const sessions = document.querySelector("[data-testid='story-sessions-rail']");
    const context = document.querySelector("[data-testid='story-context-rail']");
    const box = (el: Element | null) => el?.getBoundingClientRect().height ?? 0;
    return {
      overflow: root.scrollHeight - root.clientHeight,
      story: box(story),
      storyScroll: story?.scrollHeight ?? 0,
      sessionsClient: sessions?.clientHeight ?? 0,
      sessionsScroll: sessions?.scrollHeight ?? 0,
      contextClient: context?.clientHeight ?? 0,
      contextScroll: context?.scrollHeight ?? 0,
    };
  });
  expect(metrics.overflow).toBeLessThanOrEqual(1);
  expect(metrics.story).toBeLessThanOrEqual(viewport!.height);
  expect(metrics.storyScroll).toBeLessThanOrEqual(metrics.story + 1);
  return metrics;
}

/** The sessions list must not sit on top of the workspace tabs. */
async function expectRailClearsTabs(page: Page, rail: Locator) {
  const railBox = await rail.boundingBox();
  const tabBox = await expectTabHit(page, "Editor");
  expect(railBox).not.toBeNull();
  const overlaps =
    railBox!.x < tabBox.x + tabBox.width &&
    railBox!.x + railBox!.width > tabBox.x &&
    railBox!.y < tabBox.y + tabBox.height &&
    railBox!.y + railBox!.height > tabBox.y;
  expect(overlaps).toBe(false);
}

async function openOneSentence(page: Page) {
  await page.getByTestId("nav-mode-plan").click();
  await page.getByTestId("plan-start").click();
  await page.getByTestId("plan-start-step1").click();
  await page.getByTestId("plan-start-confirm").click();
  await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
  await expect(page.getByTestId("plan-step-bar")).toContainText("Step 1 of 9");
}

test.describe("workspace navigation", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("every workspace tab round-trips and stays clickable", async ({ page }) => {
    // Typesetting left the app (#562).
    await expect(
      page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Typesetting" }),
    ).toHaveCount(0);
    for (const name of WORKSPACES) {
      await switchWorkspace(page, name);
      await expect(page.getByRole("tab", { name, exact: true })).toHaveAttribute("aria-selected", "true");
      await expectTabHit(page, "Editor");
      await expectTabHit(page, "Story chat");
      if (name === "Story chat") {
        await expect(page.getByTestId("story-chat")).toHaveAttribute("data-placement", "full");
        await expect(page.getByTestId("story-sessions-rail")).toBeVisible();
        await expect(page.getByRole("button", { name: "Back to editor", exact: true })).toBeVisible();
        await expectChatContained(page);
      }
      if (name === "Compendium") {
        await expect(page.getByTestId("compendium-outline")).toBeVisible();
      }
      if (name === "Editor") {
        await expect(page.getByTestId("books-outline")).toBeVisible();
      }
    }

    await page.getByRole("button", { name: "Back to editor", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByRole("tab", { name: "Editor", exact: true })).toHaveAttribute("aria-selected", "true");
  });

  test("an open scene is still there after Story chat, including from the menu and the keyboard", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const content = editorContent(page);
    await content.click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type(" The lane stayed lit.");
    await expect(content).toContainText("The lane stayed lit.");

    await page.getByRole("button", { name: "View", exact: true }).click();
    await page.getByRole("menuitem", { name: "Story chat", exact: true }).click();
    const chat = page.getByTestId("story-chat");
    await expect(chat).toHaveAttribute("data-placement", "full");
    await expectRailClearsTabs(page, page.getByTestId("story-sessions-rail"));
    await expectRailClearsTabs(page, page.getByTestId("story-context-rail"));
    await chat.getByRole("button", { name: "New chat", exact: true }).click();
    await expect(page.getByLabel("Chat title")).toBeVisible();
    await page.getByTestId("story-composer").click();
    await page.keyboard.press("Control+1");
    await expect(content).toContainText("The lane stayed lit.");
    await expect(page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ })).toHaveAttribute(
      "aria-current",
      "page",
    );

    await page.keyboard.press("Control+5");
    await expect(chat).toHaveAttribute("data-placement", "full");
    await page.getByTestId("story-composer").click();
    await page.getByRole("button", { name: "Back to editor", exact: true }).click();
    await expect(content).toContainText("The lane stayed lit.");
  });

  test("the one-sentence step is restored after looking through chat threads", async ({ page }) => {
    await openOneSentence(page);
    const sentence = "A harbor navigator guides one last run for the drowned.";
    const content = editorContent(page);
    await content.click();
    await page.keyboard.type(sentence);
    await expect(content).toContainText(sentence);

    await switchWorkspace(page, "Story chat");
    const sessions = page.getByTestId("story-sessions-rail");
    await expect(sessions.getByRole("heading", { name: "Chats" })).toBeVisible();
    for (let i = 0; i < 6; i += 1) {
      await sessions.getByRole("button", { name: "New chat", exact: true }).click();
      await expect(page.getByLabel("Chat title")).toHaveValue("Story chat");
    }
    await sessions.getByRole("button", { name: /^Story chat/ }).last().click();
    await expect(page.getByLabel("Chat title")).toBeVisible();
    const metrics = await expectChatContained(page);
    expect(metrics.sessionsScroll).toBeGreaterThan(0);
    await expectRailClearsTabs(page, sessions);

    await page.getByRole("button", { name: "Back to editor", exact: true }).click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
    await expect(page.getByTestId("plan-ladder").getByTestId("plan-step-sentence")).toBeVisible();
    await expect(content).toContainText(sentence);

    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await switchWorkspace(page, "Editor");
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
    await expect(content).toContainText(sentence);
  });
});

test.describe("workspace navigation in a short or narrow window", () => {
  test("a short window keeps the tabs and the status bar when the chat rails are tall", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 560 });
    await openUniverse(page);
    await openOneSentence(page);
    await switchWorkspace(page, "Story chat");
    await page.getByTestId("story-sessions-rail").getByRole("button", { name: "New chat", exact: true }).click();
    const metrics = await expectChatContained(page);
    expect(metrics.contextScroll).toBeGreaterThan(metrics.contextClient);
    await expectTabHit(page, "Editor");
    await page.getByRole("button", { name: "Back to editor", exact: true }).click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
  });

  test("the chat list overlays the thread and still leaves the workspace tabs free", async ({ page }) => {
    await page.setViewportSize({ width: 880, height: 640 });
    await openUniverse(page);
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await switchWorkspace(page, "Story chat");
    const sessions = page.getByTestId("story-sessions-rail");
    await sessions.getByRole("button", { name: "New chat", exact: true }).click();
    await expectRailClearsTabs(page, sessions);
    await expectChatContained(page);
    const covered = await page.evaluate(() => {
      const rail = document.querySelector("[data-testid='story-sessions-rail']");
      return rail ? getComputedStyle(rail).position : "";
    });
    expect(covered).toBe("absolute");

    await page.getByRole("button", { name: "Back to editor", exact: true }).click();
    await expect(editorContent(page)).toBeVisible();
    await expect(page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });
});

test.describe("workspace navigation on a phone-width window", () => {
  test.use({ viewport: { width: 390, height: 800 } });

  test("Story chat still has a way back to the Editor", async ({ page }) => {
    await openUniverse(page);
    await expectTabHit(page, "Story chat");
    await switchWorkspace(page, "Story chat");
    await expect(page.getByTestId("story-sessions-rail")).toBeVisible();
    await expectTabHit(page, "Editor");
    await expectChatContained(page);
    // Below the phone breakpoint the outline is a visit, not a standing column.
    await switchWorkspace(page, "Editor");
    await expect(page.getByRole("tab", { name: "Editor", exact: true })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("story-back")).toHaveCount(0);
    await page.getByRole("button", { name: "Outline", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await switchWorkspace(page, "Compendium");
    await expect(page.getByRole("tab", { name: "Compendium", exact: true })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("story-chat")).toHaveAttribute("data-placement", "dock");
    await page.getByRole("tab", { name: "Editor", exact: true }).click();
    await expect(page.getByRole("tab", { name: "Editor", exact: true })).toHaveAttribute("aria-selected", "true");
  });
});
