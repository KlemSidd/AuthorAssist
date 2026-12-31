import { expect, test } from "./fixtures";
import { type Locator } from "@playwright/test";
import { editorContent, openContext, openUniverse, switchWorkspace } from "./helpers";

async function glyphDirection(locator: Locator): Promise<string> {
  return locator.evaluate((el) => {
    const svg = el.querySelector("svg");
    const path = svg?.querySelector("path");
    if (!(svg instanceof SVGSVGElement) || !path) {
      return "missing";
    }
    const point = svg.createSVGPoint();
    point.x = 5.4;
    point.y = 8;
    const ctm = path.getScreenCTM();
    if (!ctm) {
      return "missing";
    }
    const at = point.matrixTransform(ctm);
    const box = svg.getBoundingClientRect();
    const dx = at.x - (box.left + box.width / 2);
    const dy = at.y - (box.top + box.height / 2);
    if (Math.abs(dx) > Math.abs(dy)) {
      return dx < 0 ? "left" : "right";
    }
    return dy < 0 ? "up" : "down";
  });
}

function assistant(page: import("@playwright/test").Page) {
  return page.getByTestId("assistant-panel");
}

async function openWorkshopFromTools(page: import("@playwright/test").Page) {
  await page.getByRole("button", { name: "Tools" }).click();
  await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Workshop…" }).click();
  await expect(assistant(page)).toHaveAttribute("data-open", "true");
  await expect(assistant(page).getByTestId("story-kind")).toHaveText("Workshop");
}

function overlaps(a: { x: number; y: number; width: number; height: number }, b: { x: number; y: number; width: number; height: number }) {
  const slop = 1;
  return a.x < b.x + b.width - slop && a.x + a.width > b.x + slop && a.y < b.y + b.height - slop && a.y + a.height > b.y + slop;
}

test.describe("Jobs and Inbox chrome", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("the page is the room until a visit opens", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(page.getByRole("button", { name: "Get latest" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Save to remote" })).toHaveCount(0);
    await expect(assistant(page)).toHaveAttribute("data-open", "false");
    await expect(page.getByTestId("inbox-dock")).toBeHidden();

    await page.getByRole("button", { name: "Sync: Off" }).click();
    await expect(page.getByRole("button", { name: "Get latest" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Save to remote" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("button", { name: "Get latest" })).toHaveCount(0);

    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: "Focus", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeHidden();
    await expect(page.getByTestId("editor")).toBeVisible();
    await page.getByRole("button", { name: "Focus", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeVisible();
  });

  test("the outline column collapses without closing the assistant", async ({ page }) => {
    const outline = page.getByTestId("books-outline");
    const chapter = outline.getByRole("treeitem", { name: "Chapter 1", exact: true }).locator("> .row-label .name");
    const scene = outline.getByRole("treeitem", { name: "Harbor night", exact: true }).locator("> .row-label .name");
    const chapterBox = await chapter.boundingBox();
    const sceneBox = await scene.boundingBox();
    expect(chapterBox).toBeTruthy();
    expect(sceneBox).toBeTruthy();
    expect(sceneBox!.y).toBeGreaterThan(chapterBox!.y + chapterBox!.height - 1);
    expect(sceneBox!.x).toBeGreaterThan(chapterBox!.x + 8);
    expect(sceneBox!.x).toBeLessThan(chapterBox!.x + 28);

    await openWorkshopFromTools(page);

    await page.getByRole("button", { name: "Hide outline", exact: true }).click();
    await expect(outline).toBeHidden();
    await expect(assistant(page)).toHaveAttribute("data-open", "true");
    await expect(page.getByRole("tab", { name: "Editor" })).toBeVisible();

    await page.getByRole("button", { name: "Show outline", exact: true }).click();
    await expect(outline).toBeVisible();
    await expect(assistant(page)).toHaveAttribute("data-open", "true");

    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: "Outline", exact: true }).click();
    await expect(outline).toBeHidden();
    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: "Outline", exact: true }).click();
    await expect(outline).toBeVisible();

    await switchWorkspace(page, "Compendium");
    const comp = page.getByTestId("compendium-outline");
    const header = comp.getByRole("treeitem", { name: /^Characters/ }).locator("> .row-label .name");
    const sheet = comp.getByRole("treeitem", { name: "test", exact: true }).locator("> .row-label .name");
    const headerBox = await header.boundingBox();
    const sheetBox = await sheet.boundingBox();
    expect(headerBox).toBeTruthy();
    expect(sheetBox).toBeTruthy();
    expect(sheetBox!.y).toBeGreaterThan(headerBox!.y + headerBox!.height - 1);
    expect(sheetBox!.x).toBeGreaterThan(headerBox!.x + 8);
    expect(sheetBox!.x).toBeLessThan(headerBox!.x + 28);

    await page.getByRole("button", { name: "Hide outline", exact: true }).click();
    await expect(comp).toBeHidden();
    await expect(assistant(page)).toHaveAttribute("data-open", "true");
  });

  test("a scene row opens that scene", async ({ page }) => {
    const outline = page.getByTestId("books-outline");
    const chapterLabel = outline.getByRole("treeitem", { name: "Chapter 1", exact: true }).locator("> .row-label");
    const scene = outline.getByRole("treeitem", { name: "Harbor night", exact: true }).locator("> .row-label .name");
    const labelBox = await chapterLabel.boundingBox();
    const sceneBox = await scene.boundingBox();
    expect(labelBox).toBeTruthy();
    expect(sceneBox).toBeTruthy();
    expect(labelBox!.y + labelBox!.height).toBeLessThanOrEqual(sceneBox!.y + 1);

    await scene.click();
    await expect(editorContent(page)).toContainText("The tide pulled at the pilings");

    await outline.getByRole("treeitem", { name: "Pilings", exact: true }).locator("> .row-label .name").click();
    await expect(editorContent(page)).toContainText("Under the pier");
    await expect(editorContent(page)).not.toContainText("The tide pulled at the pilings");

    await outline.getByRole("treeitem", { name: "Lanterns", exact: true }).locator("> .row-label .name").click();
    await expect(editorContent(page)).toContainText("Lamps along the market");
  });

  test("a phone outline visit still covers the page", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 800 });
    await expect(page.getByTestId("books-outline")).toBeHidden();
    await page.getByRole("button", { name: "Outline", exact: true }).click();
    const outline = page.getByTestId("books-outline");
    await expect(outline).toBeVisible();
    const box = await outline.boundingBox();
    expect(box?.width ?? 0).toBeGreaterThan(300);
    await expect(page.getByRole("button", { name: "Hide outline", exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: "Page", exact: true }).click();
    await expect(outline).toBeHidden();
  });

  test("edge chevrons hide and restore the assistant; the inbox is one of its tabs", async ({ page }) => {
    const board = page.getByTestId("book-board");
    const outline = page.getByTestId("books-outline");
    const chapter = outline.getByRole("treeitem", { name: "Chapter 1", exact: true }).locator("> .row-label .name");
    const hideOutline = page.getByRole("button", { name: "Hide outline", exact: true });
    const showAssistant = assistant(page).getByRole("button", { name: "Show assistant", exact: true }).first();
    // One right-hand surface: no separate inbox column or chevron.
    await expect(page.getByRole("button", { name: "Show inbox", exact: true })).toHaveCount(0);

    const hideOutlineBox = await hideOutline.boundingBox();
    const chapterBox = await chapter.boundingBox();
    const boardBox = await board.boundingBox();
    const showAssistantBox = await showAssistant.boundingBox();
    expect(hideOutlineBox && chapterBox && boardBox && showAssistantBox).toBeTruthy();
    expect(overlaps(hideOutlineBox!, chapterBox!)).toBe(false);
    expect(overlaps(hideOutlineBox!, boardBox!)).toBe(false);
    expect(overlaps(showAssistantBox!, boardBox!)).toBe(false);
    expect(await glyphDirection(hideOutline)).toBe("left");
    expect(await glyphDirection(showAssistant)).toBe("left");

    await showAssistant.click();
    const panel = assistant(page);
    await expect(panel).toHaveAttribute("data-open", "true");
    const hideAssistant = panel.getByRole("button", { name: "Hide assistant", exact: true });
    await expect(hideAssistant).toHaveAttribute("aria-expanded", "true");
    expect(await glyphDirection(hideAssistant)).toBe("right");
    const hideBox = await hideAssistant.boundingBox();
    const tabs = await panel.getByRole("tablist", { name: "Assistant" }).boundingBox();
    expect(hideBox && tabs).toBeTruthy();
    expect(overlaps(hideBox!, tabs!)).toBe(false);
    await hideAssistant.click();
    await expect(panel).toHaveAttribute("data-open", "false");

    await outline.getByRole("treeitem", { name: "Harbor night", exact: true }).locator("> .row-label .name").click();
    const editorBox = await page.getByTestId("editor").boundingBox();
    const railBox = await page.getByTestId("assistant-rail").boundingBox();
    expect(editorBox && railBox).toBeTruthy();
    expect(overlaps(railBox!, editorBox!)).toBe(false);

    // The top-bar Inbox opens the panel on its Inbox tab and closes it again.
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const inbox = page.getByTestId("inbox-dock");
    await expect(inbox).toBeVisible();
    await expect(panel).toHaveAttribute("data-open", "true");
    await expect(panel.getByTestId("assistant-tab-inbox")).toHaveAttribute("aria-selected", "true");
    const inboxBox = await inbox.boundingBox();
    const editorWithInbox = await page.getByTestId("editor").boundingBox();
    expect(inboxBox && editorWithInbox).toBeTruthy();
    expect(overlaps(inboxBox!, editorWithInbox!)).toBe(false);
    await page.getByRole("button", { name: /^Inbox/ }).click();
    await expect(inbox).toBeHidden();
    await expect(panel).toHaveAttribute("data-open", "false");

    await hideOutline.click();
    const showOutline = page.getByRole("button", { name: "Show outline", exact: true });
    await expect(outline).toBeHidden();
    expect(await glyphDirection(showOutline)).toBe("right");
    const showOutlineBox = await showOutline.boundingBox();
    const editorHiddenNav = await page.getByTestId("editor").boundingBox();
    expect(showOutlineBox && editorHiddenNav).toBeTruthy();
    expect(overlaps(showOutlineBox!, editorHiddenNav!)).toBe(false);
  });

  test("Tools lists Extract and Check; Workshop opens a Workshop session", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(assistant(page)).toHaveAttribute("data-open", "false");
    await expect(page.getByRole("button", { name: "Jobs", exact: true })).toHaveCount(0);

    await page.getByRole("button", { name: "Tools" }).click();
    const menu = page.getByTestId("tools-menu");
    await expect(menu.getByRole("menuitem", { name: "Extract", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Check", exact: true })).toBeVisible();
    await expect(assistant(page)).toHaveAttribute("data-open", "false");

    await menu.getByRole("menuitem", { name: "Workshop…" }).click();
    const panel = assistant(page);
    await expect(panel).toHaveAttribute("data-open", "true");
    await expect(panel.getByTestId("story-kind")).toHaveText("Workshop");
    await expect(panel.getByTestId("story-composer")).toBeVisible();
    await expect(panel.getByText("Calculator on")).toBeVisible();
    await expect(panel.getByTestId("outside-tools")).toHaveCount(0);
    await expect(panel.getByRole("button", { name: "Extract", exact: true })).toHaveCount(0);
    await expect(page.getByTestId("jobs-dock")).toHaveCount(0);
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(page.getByTestId("compendium-outline")).toContainText("Characters");
  });

  test("Inbox dock stays open with the Compendium outline", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByRole("button", { name: /^Inbox/ }).click();

    await expect(page.getByTestId("inbox-dock")).toBeVisible();
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
  });

  test("accepting the inbox shows the new character on the open outline", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    const outline = page.getByTestId("compendium-outline");
    await expect(outline).toContainText("test");
    await expect(outline).not.toContainText("Irene Adler");

    await page.getByRole("button", { name: /^Inbox/ }).click();
    await page.getByRole("button", { name: "Accept all remaining" }).click();

    await expect(outline).toContainText("Irene Adler");
    await expect(outline).toContainText("test");
    // The Inbox is a tab of the panel, and it stays on that tab after Accept.
    await expect(page.getByTestId("inbox-dock")).toBeVisible();
    await expect(page.getByTestId("impact-banner")).toBeVisible();
    await expect(page.getByRole("button", { name: "Check impact" })).toBeVisible();
  });

  test("the Inbox opens as a tab beside Workshop, never as a second column", async ({ page }) => {
    await openWorkshopFromTools(page);
    const panel = assistant(page);
    await page.getByRole("button", { name: /^Inbox/ }).click();

    await expect(panel).toHaveAttribute("data-open", "true");
    await expect(page.getByTestId("inbox-dock")).toBeVisible();
    await expect(panel.getByTestId("story-composer")).toBeHidden();
    await expect(page.getByTestId("books-outline")).toBeVisible();

    // Back on Chat, the Workshop session is where it was.
    await panel.getByTestId("assistant-tab-chat").click();
    await expect(panel.getByTestId("story-kind")).toHaveText("Workshop");
    await expect(page.getByTestId("inbox-dock")).toBeHidden();
  });

  test("a scene right-click offers Extract and Check", async ({ page }) => {
    await page
      .getByTestId("books-outline")
      .getByRole("treeitem", { name: /Harbor night/ })
      .click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Extract", exact: true })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Check", exact: true })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Workshop", exact: true })).toBeVisible();

    await page.getByTestId("book-the-wake").locator(".nav-label").click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Remove book" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Extract", exact: true })).toHaveCount(0);
  });

  test("the editor right-click offers Extract, Check, and Workshop", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editorContent(page).click({ button: "right" });
    const menu = page.getByTestId("editor-menu");
    await expect(menu.getByRole("menuitem", { name: "Cut", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Copy", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Paste", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Extract", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Check", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Workshop", exact: true })).toBeVisible();
  });

  test("a Compendium editor right-click offers Workshop", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    await editorContent(page).click({ button: "right" });
    const menu = page.getByTestId("editor-menu");
    await expect(menu.getByRole("menuitem", { name: "Workshop", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Extract", exact: true })).toHaveCount(0);
    await expect(assistant(page)).toHaveAttribute("data-open", "false");
    await menu.getByRole("menuitem", { name: "Workshop", exact: true }).click();
    await expect(assistant(page)).toHaveAttribute("data-open", "true");
    await expect(assistant(page).getByTestId("story-kind")).toHaveText("Workshop");
    await openContext(assistant(page));
    await expect(assistant(page).getByTestId("story-attachment")).toContainText("test");
  });

  test("a Compendium sheet right-click opens Workshop", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page
      .getByTestId("compendium-outline")
      .getByRole("treeitem", { name: "test", exact: true })
      .click({ button: "right" });
    await page.getByRole("menuitem", { name: "Workshop", exact: true }).click();
    const panel = assistant(page);
    await expect(panel).toHaveAttribute("data-open", "true");
    await expect(panel.getByTestId("story-kind")).toHaveText("Workshop");
    await openContext(panel);
    await expect(panel.getByTestId("story-attachment")).toContainText("test");
    await expect(page.getByTestId("compendium-inspector")).toBeVisible();
  });

  test("a queued patch row shows in Activity without the token stream", async ({ page }) => {
    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: "Assistant", exact: true }).click();
    await assistant(page).getByTestId("assistant-tab-activity").click();
    await expect(assistant(page).getByTestId("assistant-activity")).toBeVisible();
    await page.waitForFunction(() => {
      const count = (
        window as unknown as { __tauriListenerCount?: (event: string) => number }
      ).__tauriListenerCount?.("job:event");
      return (count ?? 0) > 0;
    });

    await page.evaluate(() => {
      const emit = (window as unknown as {
        __emitTauri?: (event: string, payload: unknown) => void;
      }).__emitTauri;
      emit?.("job:event", {
        type: "text_delta",
        delta: "token-soup-should-stay-hidden",
      });
      emit?.("job:event", {
        type: "tool_start",
        toolName: "read",
      });
      emit?.("job:event", {
        type: "patch_enqueued",
        patchId: "pat_01",
        summary: "Add lantern",
        paths: ["books/the-wake/content/ccccccccccccc.nwd"],
        findings: [
          {
            id: "f1",
            severity: "warning",
            message: "Day length changed",
            compendiumId: "mara",
          },
        ],
      });
    });

    await expect(page.getByTestId("books-outline")).toContainText("Harbor night");
    const patch = page.getByTestId("job-patch-row");
    await expect(patch).toBeVisible();
    await expect(patch).toContainText("Add lantern in Harbor night.");
    await expect(patch).not.toContainText("books/the-wake/content");
    const finding = page.getByTestId("job-finding-row");
    await expect(finding).toBeVisible();
    await expect(finding).toContainText("mara. A warning: Day length changed.");
    await expect(page.getByText("token-soup-should-stay-hidden")).toBeHidden();
    await expect(page.getByTestId("job-session")).toHaveCount(0);
    await page.getByTestId("job-stream").getByRole("button", { name: "Read the reply" }).click();
    const reply = page.getByTestId("job-stream").locator(".reply");
    await expect(reply).toContainText("Using read.");
    await expect(reply).not.toContainText("→");
    const face = await reply.evaluate((el) => {
      const style = getComputedStyle(el);
      return {
        family: style.fontFamily,
        body: getComputedStyle(document.body).fontFamily,
        border: style.borderTopWidth,
        background: style.backgroundColor,
        whiteSpace: style.whiteSpace,
      };
    });
    expect(face.family).toBe(face.body);
    expect(face.border).toBe("0px");
    expect(face.background).toBe("rgba(0, 0, 0, 0)");
    expect(face.whiteSpace).toBe("pre-wrap");

    await patch.click();
    await expect(page.getByTestId("inbox-dock")).toBeVisible();
    await expect(page.getByTestId("inbox-dock")).toContainText("Add lantern");
  });

  test("an MCP patch shows the connection it came from", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    await page.getByRole("button", { name: /Fix the tide/ }).click();

    const origin = page.getByTestId("patch-origin");
    await expect(origin).toBeVisible();
    await expect(origin).toContainText("From Cursor (MCP)");
    await expect(origin).toContainText("reported as cursor 1.2.3");
  });

  test("a file patch opens a full-width merge without hiding the outline", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    await expect(page.getByTestId("inbox-dock")).toContainText("Add lantern");

    await page.getByRole("button", { name: /Add lantern/ }).click();

    await expect(page.getByTestId("patch-merge")).toBeVisible();
    await expect(page.getByTestId("patch-merge")).toContainText("Harbor night");
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByTestId("books-outline")).toContainText("The Wake");
  });

  test("a Check run opens Activity, and Abort stays on the status line", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Check", exact: true }).click();
    const panel = assistant(page);
    await expect(panel).toHaveAttribute("data-open", "true");
    const activity = panel.getByTestId("assistant-activity");
    await expect(activity).toBeVisible();
    await expect(activity.getByTestId("job-wait")).toBeVisible();
    await expect(activity.getByRole("button", { name: "Abort" })).toHaveCount(0);
    await expect(page.locator("footer").getByRole("button", { name: "Abort" })).toBeVisible();
    await expect(page.locator("footer").getByTestId("job-wait")).toHaveCount(0);
  });

  test("Workshop pins the open scene in a Workshop session", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await openWorkshopFromTools(page);
    const panel = assistant(page);
    await openContext(panel);
    await expect(panel.getByTestId("story-attachment")).toContainText("Harbor night");
    await expect(panel.getByRole("combobox", { name: "Compendium for this message" })).toHaveText("Queue Compendium changes");
    await panel.getByTestId("story-composer").fill("How long is the day?");
    await panel.getByTestId("story-send").click();
    await expect
      .poll(() =>
        page.evaluate(() => (window as unknown as { __AA_LAST_STORY_SEND__?: { kind?: string; levels?: Record<string, string> } }).__AA_LAST_STORY_SEND__ ?? null),
      )
      .toMatchObject({ kind: "workshop", levels: { Compendium: "propose" } });
  });

  test("a proposal is one sentence, and Accept all sits at the end", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    const lantern = dock.getByRole("button", { name: "Add lantern in Harbor night." });
    const tide = dock.getByRole("button", { name: "Fix the tide in Harbor night." });
    await expect(lantern).toBeVisible();
    await expect(tide).toBeVisible();
    await expect(dock.getByText("books/the-wake/content")).toHaveCount(0);

    const accepts = dock.getByRole("button", { name: "Accept", exact: true });
    await expect(accepts).toHaveCount(2);
    await expect(accepts.nth(0)).toHaveClass(/primary/);
    await expect(accepts.nth(1)).toHaveClass(/primary/);
    await expect(dock.getByRole("button", { name: "Reject", exact: true })).toHaveCount(2);

    const all = dock.getByRole("button", { name: "Accept all remaining" });
    await expect(all).toHaveCount(1);
    await expect(all).not.toHaveClass(/primary/);
    const lanternBox = await lantern.boundingBox();
    const allBox = await all.boundingBox();
    expect(lanternBox).not.toBeNull();
    expect(allBox).not.toBeNull();
    if (!lanternBox || !allBox) {
      return;
    }
    expect(allBox.y).toBeGreaterThan(lanternBox.y + lanternBox.height - 1);

    await accepts.nth(1).click();
    await expect(dock.getByRole("button", { name: /Fix the tide/ })).toContainText("Accepted.");
    await expect(dock.getByRole("button", { name: "Accept", exact: true })).toHaveCount(1);
    await expect(all).toHaveCount(0);
    await expect(page.getByTestId("patch-merge")).toBeHidden();
  });
});

test.describe("Inbox sentences", () => {
  test("an empty inbox is one sentence", async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem("aa-e2e-inbox", "empty");
    });
    await openUniverse(page);
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    await expect(dock.getByText("Nothing is waiting.")).toBeVisible();
    await expect(dock.getByRole("button", { name: "Accept all remaining" })).toHaveCount(0);
    await expect(dock.getByText("No pending patches.")).toHaveCount(0);
    await expect(dock.locator(".badge")).toHaveCount(0);
  });

  test("a stale proposal names Reject and stays calm", async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem("aa-e2e-inbox", "stale");
    });
    await openUniverse(page);
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    const row = dock.getByRole("button", { name: "Harbor night changed on disk. Reject this proposal." });
    await expect(row).toBeVisible();
    await expect(dock.getByRole("button", { name: "Accept", exact: true })).toHaveCount(0);
    await expect(dock.getByRole("button", { name: "Reject", exact: true })).toBeVisible();
    await expect(dock.getByRole("button", { name: "Accept all remaining" })).toHaveCount(0);
    await expect(dock.getByText("File changed since enqueue")).toHaveCount(0);
    const tone = await row.evaluate((el) => {
      const probe = document.createElement("span");
      probe.style.color = "var(--aa-danger)";
      document.body.append(probe);
      const danger = getComputedStyle(probe).color;
      probe.remove();
      return { color: getComputedStyle(el).color, danger };
    });
    expect(tone.color).not.toBe(tone.danger);
  });
});

test.describe("Workshop outside tools", () => {
  test("lists the approved tools unticked and sends the ones the writer ticks", async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem("aa-e2e-mcp-client", "1");
    });
    await openUniverse(page);
    await openWorkshopFromTools(page);
    const panel = assistant(page);
    await openContext(panel);
    const tools = panel.getByTestId("outside-tools");
    await expect(tools.getByRole("checkbox", { name: "Ephemeris / echo" })).not.toBeChecked();
    await expect(tools.getByRole("checkbox", { name: "Ephemeris / slow" })).not.toBeChecked();
    await expect(tools.getByText(/Text you allow the agent to send to outside tools leaves AuthorAssist\./)).toBeVisible();
    await tools.getByRole("checkbox", { name: "Ephemeris / echo" }).check();
    await expect(tools.getByRole("checkbox", { name: "Ephemeris / echo" })).toBeChecked();
    await panel.getByTestId("story-composer").fill("Compute the year.");
    await panel.getByTestId("story-send").click();
    await expect
      .poll(() =>
        page.evaluate(() => {
          const last = (window as unknown as { __AA_LAST_STORY_SEND__?: { outsideTools?: string[] } })
            .__AA_LAST_STORY_SEND__;
          return last?.outsideTools ?? null;
        }),
      )
      .toEqual(["mcs_fix/echo"]);
  });
});
