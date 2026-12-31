import { expect, test } from "./fixtures";
import { type Page } from "@playwright/test";
import { editorContent, openUniverse, switchWorkspace } from "./helpers";

// Selection rewrite (design § Selection rewrite, #115).

const SCENE_LINE = "The tide pulled at the pilings";

/**
 * Put the DOM selection on (or, with `collapseAt`, inside) a run of text in
 * the open editor. CodeMirror reads the DOM selection like a writer's drag.
 */
async function selectText(page: Page, text: string, collapseAt?: number) {
  await page.evaluate(
    ({ needle, at }) => {
      const content = document.querySelector(".cm-content:not([hidden])") as HTMLElement | null;
      if (!content) throw new Error("no editor");
      content.focus();
      const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const idx = (node.textContent ?? "").indexOf(needle);
        if (idx < 0) continue;
        const range = document.createRange();
        if (at == null) {
          range.setStart(node, idx);
          range.setEnd(node, idx + needle.length);
        } else {
          range.setStart(node, idx + at);
          range.collapse(true);
        }
        const sel = window.getSelection();
        sel?.removeAllRanges();
        sel?.addRange(range);
        return;
      }
      throw new Error(`not found: ${needle}`);
    },
    { needle: text, at: collapseAt ?? null },
  );
  // Let CodeMirror read the selection change.
  await page.waitForTimeout(50);
}

async function startFromMenu(page: Page) {
  await editorContent(page).getByText(SCENE_LINE).click({ button: "right" });
  await page.getByTestId("editor-menu").getByRole("menuitem", { name: "Rewrite selection…" }).click();
  await expect(page.getByTestId("rewrite-panel")).toBeVisible();
}

/** Start from the Tools menu, which leaves the editor selection alone. */
async function startFromTools(page: Page) {
  await page.getByRole("button", { name: "Tools" }).click();
  await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Rewrite selection…" }).click();
  await expect(page.getByTestId("rewrite-panel")).toBeVisible();
}

test.describe("Selection rewrite", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      (window as unknown as { __aaRewriteAnswer?: (r: { selection: string }) => string }).__aaRewriteAnswer = (r) =>
        r.selection.replace("pulled", "pulls");
    });
    await openUniverse(page);
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(editorContent(page)).toContainText(SCENE_LINE);
  });

  test("preview, Apply, and one Undo, attributed as a rewrite", async ({ page }) => {
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await expect(panel).toContainText("6 words selected");
    await panel.getByTestId("rewrite-preset-present-tense").click();
    await panel.getByTestId("rewrite-run").click();
    const diff = panel.getByTestId("rewrite-diff");
    await expect(diff.locator("del")).toHaveText("pulled ");
    await expect(diff.locator("ins")).toHaveText("pulls ");
    const asked = await page.evaluate(() => (window as unknown as { __AA_LAST_REWRITE__?: Record<string, unknown> }).__AA_LAST_REWRITE__);
    expect(asked).toMatchObject({ preset: "present-tense", selection: SCENE_LINE });
    expect(String(asked?.path)).toMatch(/^books\/the-wake\/content\/.+\.nwd$/);
    // Nothing changes until Apply.
    await expect(editorContent(page)).toContainText(SCENE_LINE);

    await panel.getByTestId("rewrite-apply").click();
    await expect(panel).toHaveCount(0);
    await expect(editorContent(page)).toContainText("The tide pulls at the pilings");
    await expect
      .poll(() => page.evaluate(() => JSON.stringify((window as unknown as { __AA_ATTR_CHANGES__?: unknown }).__AA_ATTR_CHANGES__ ?? [])))
      .toContain('"job":"rewrite"');
    const changes = await page.evaluate(
      () => (window as unknown as { __AA_ATTR_CHANGES__?: { job?: string; source?: string }[] }).__AA_ATTR_CHANGES__ ?? [],
    );
    expect(changes.filter((c) => c.job === "rewrite").every((c) => c.source === "tooling-llm")).toBe(true);

    await page.keyboard.press("ControlOrMeta+z");
    await expect(editorContent(page)).toContainText(SCENE_LINE);
  });

  test("Discard leaves the text alone, and Try again asks once more", async ({ page }) => {
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await panel.getByTestId("rewrite-preset-free").click();
    await expect(panel.getByTestId("rewrite-run")).toBeDisabled();
    await panel.getByTestId("rewrite-instruction").fill("Make it terser.");
    await panel.getByTestId("rewrite-run").click();
    await expect(panel.getByTestId("rewrite-diff")).toBeVisible();
    await page.evaluate(() => {
      (window as unknown as { __AA_LAST_REWRITE__?: unknown }).__AA_LAST_REWRITE__ = null;
    });
    await panel.getByTestId("rewrite-again").click();
    await expect
      .poll(() => page.evaluate(() => (window as unknown as { __AA_LAST_REWRITE__?: { instruction?: string } }).__AA_LAST_REWRITE__?.instruction ?? null))
      .toBe("Make it terser.");
    await panel.getByTestId("rewrite-discard").click();
    await expect(panel).toHaveCount(0);
    await expect(editorContent(page)).toContainText(SCENE_LINE);
    const changes = await page.evaluate(
      () => (window as unknown as { __AA_ATTR_CHANGES__?: { job?: string }[] }).__AA_ATTR_CHANGES__ ?? [],
    );
    expect(changes.some((c) => c.job === "rewrite")).toBe(false);
  });

  test("a span that changed while the rewrite ran is not applied", async ({ page }) => {
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await panel.getByTestId("rewrite-preset-present-tense").click();
    await panel.getByTestId("rewrite-run").click();
    await expect(panel.getByTestId("rewrite-diff")).toBeVisible();
    // The writer edits inside the selected words before choosing Apply.
    await selectText(page, SCENE_LINE, 4);
    await page.keyboard.type("high ");
    await expect(editorContent(page)).toContainText("The high tide pulled");
    await panel.getByTestId("rewrite-apply").click();
    await expect(panel.getByTestId("rewrite-error")).toContainText("The text changed");
    await expect(editorContent(page)).toContainText("The high tide pulled");
  });

  test("works the same in Source view", async ({ page }) => {
    await page.getByTestId("look-source").click();
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await panel.getByTestId("rewrite-preset-present-tense").click();
    await panel.getByTestId("rewrite-run").click();
    await panel.getByTestId("rewrite-apply").click();
    await expect(editorContent(page)).toContainText("The tide pulls at the pilings");
    await page.keyboard.press("ControlOrMeta+z");
    await expect(editorContent(page)).toContainText(SCENE_LINE);
  });

  test("Tools offers Rewrite selection, and it asks for a selection first", async ({ page }) => {
    await editorContent(page).click();
    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Rewrite selection…" }).click();
    await expect(page.getByTestId("rewrite-panel")).toHaveCount(0);
    await expect(page.getByText("Select some prose in a manuscript document to rewrite it.")).toBeVisible();
  });

  test("a Compendium sheet offers no rewrite", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    await editorContent(page).click({ button: "right" });
    const menu = page.getByTestId("editor-menu");
    await expect(menu.getByRole("menuitem", { name: "Workshop", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "Rewrite selection…" })).toHaveCount(0);
  });

  test("a new selection starts a fresh rewrite", async ({ page }) => {
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await panel.getByTestId("rewrite-preset-present-tense").click();
    await panel.getByTestId("rewrite-run").click();
    await expect(panel.getByTestId("rewrite-diff")).toBeVisible();

    await selectText(page, "pilings");
    await startFromTools(page);
    await expect(panel).toContainText("1 word selected");
    await expect(panel.getByTestId("rewrite-diff")).toHaveCount(0);
    await expect(panel.getByTestId("rewrite-run")).toBeVisible();
    await expect(editorContent(page)).toContainText(SCENE_LINE);
  });

  test("a run in flight is stopped when the selection changes", async ({ page }) => {
    await page.evaluate(() => {
      (window as unknown as { __aaRewriteDelay?: number }).__aaRewriteDelay = 5000;
    });
    await selectText(page, SCENE_LINE);
    await startFromMenu(page);
    const panel = page.getByTestId("rewrite-panel");
    await panel.getByTestId("rewrite-preset-present-tense").click();
    await panel.getByTestId("rewrite-run").click();

    await selectText(page, "pilings");
    await startFromTools(page);
    const aborted = () => page.evaluate(() => (window as unknown as { __aaRewriteAborted?: boolean }).__aaRewriteAborted);
    // The 5 s mock delay leaves ample time for the UI steps above; the abort lands well before it.
    await expect.poll(aborted, { timeout: 4000 }).toBe(true);
    await expect(panel).toContainText("1 word selected");
    // The mock clears the flag when the stopped run settles; the old answer never lands.
    await expect.poll(aborted, { timeout: 8000 }).toBe(false);
    await expect(panel.getByTestId("rewrite-diff")).toHaveCount(0);
    await expect(panel.getByTestId("rewrite-run")).toBeVisible();
    await expect(editorContent(page)).toContainText(SCENE_LINE);
  });
});
