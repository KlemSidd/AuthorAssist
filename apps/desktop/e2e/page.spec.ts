import { expect, test } from "./fixtures";
import { type Page } from "@playwright/test";
import { editorContent, openUniverse, switchWorkspace } from "./helpers";

async function pageColors(page: Page) {
  return page.evaluate(() => {
    const editor = document.querySelector('[data-testid="editor"] .cm-editor') as HTMLElement | null;
    const content = document.querySelector('[data-testid="editor"] .cm-content') as HTMLElement | null;
    const heading = document.querySelector('[data-testid="editor"] .aa-heading') as HTMLElement | null;
    const scroller = document.querySelector('[data-testid="editor"] .cm-scroller') as HTMLElement | null;
    if (!editor || !content || !scroller) {
      return null;
    }
    const contentStyle = getComputedStyle(content);
    const headingStyle = heading ? getComputedStyle(heading) : null;
    return {
      body: getComputedStyle(document.body).backgroundColor,
      bodyFamily: getComputedStyle(document.body).fontFamily,
      paper: getComputedStyle(editor).backgroundColor,
      scroller: getComputedStyle(scroller).backgroundColor,
      family: contentStyle.fontFamily,
      headingFamily: headingStyle?.fontFamily ?? "",
      contentSize: parseFloat(contentStyle.fontSize),
      headingSize: headingStyle ? parseFloat(headingStyle.fontSize) : 0,
      lineHeight: parseFloat(contentStyle.lineHeight),
    };
  });
}

test.describe("manuscript page", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("a scene reads as a page in both themes, and find still opens", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const editor = page.getByTestId("editor");
    await expect(editorContent(page)).toContainText("The tide pulled");
    await expect(editor.locator(".cm-lineNumbers")).toHaveCount(0);
    await expect(editor.locator(".cm-foldGutter")).toHaveCount(0);

    const content = editor.locator(".cm-content").filter({ visible: true });
    const scroller = editor.locator(".cm-scroller").filter({ visible: true });
    const contentBox = await content.boundingBox();
    const scrollerBox = await scroller.boundingBox();
    expect(contentBox).not.toBeNull();
    expect(scrollerBox).not.toBeNull();
    if (!contentBox || !scrollerBox) {
      return;
    }
    expect(scrollerBox.width - contentBox.width).toBeGreaterThan(48);
    expect(Math.abs(contentBox.x + contentBox.width / 2 - (scrollerBox.x + scrollerBox.width / 2))).toBeLessThan(16);

    const dark = await pageColors(page);
    expect(dark).not.toBeNull();
    if (!dark) {
      return;
    }
    expect(dark.paper).toBe(dark.scroller);
    expect(dark.paper).not.toBe(dark.body);
    expect(dark.family).not.toBe(dark.bodyFamily);
    expect(dark.headingFamily).not.toBe(dark.bodyFamily);
    expect(dark.headingSize).toBeGreaterThan(dark.contentSize);
    expect(dark.lineHeight / dark.contentSize).toBeGreaterThan(1.5);

    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: "Light", exact: true }).click();
    const light = await pageColors(page);
    expect(light).not.toBeNull();
    if (!light) {
      return;
    }
    expect(light.paper).not.toBe(dark.paper);
    expect(light.paper).not.toBe(light.body);
    expect(light.paper).toBe(light.scroller);

    await page.getByRole("button", { name: "Edit" }).click();
    await page.getByRole("menuitem", { name: "Find", exact: true }).click();
    await expect(editor.locator(".cm-panel")).toBeVisible();
  });

  test("an unopened sheet is one sentence and one action on the paper", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    const empty = page.getByTestId("empty-page");
    await expect(empty).toBeVisible();
    await expect(empty.locator("p")).toHaveCount(1);
    await expect(empty.getByRole("button")).toHaveCount(1);
    const colors = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="empty-page"]') as HTMLElement;
      return {
        page: getComputedStyle(el).backgroundColor,
        body: getComputedStyle(document.body).backgroundColor,
      };
    });
    expect(colors.page).not.toBe(colors.body);

    page.once("dialog", (dialog) => {
      void dialog.accept("Page Sheet");
    });
    await empty.getByRole("button", { name: "New character" }).click();
    await expect(editorContent(page)).toContainText("Page Sheet");
    await expect(empty).toHaveCount(0);
  });

  test("a file patch uses the same page, and Accept is the primary", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    await page.getByRole("button", { name: /Add lantern/ }).click();
    const merge = page.getByTestId("patch-merge");
    await expect(merge).toBeVisible();
    await expect(merge.locator(".cm-lineNumbers")).toHaveCount(0);
    await expect(merge.locator(".cm-foldGutter")).toHaveCount(0);
    await expect(merge.locator(".cm-content")).toContainText("lantern");

    const accepts = merge.getByRole("button", { name: "Accept", exact: true });
    expect(await accepts.count()).toBeGreaterThan(0);
    const count = await accepts.count();
    for (let i = 0; i < count; i += 1) {
      await expect(accepts.nth(i)).toHaveClass(/primary/);
    }
    await expect(merge.locator(".cm-changedLine, .cm-deletedLine").first()).toBeVisible();

    const marked = await page.evaluate(() => {
      const root = document.querySelector('[data-testid="patch-merge"]') as HTMLElement;
      const scroller = root.querySelector(".cm-scroller") as HTMLElement;
      const changed = root.querySelector(".cm-changedLine, .cm-deletedLine") as HTMLElement;
      return {
        scroller: getComputedStyle(scroller).backgroundColor,
        changed: getComputedStyle(changed).backgroundColor,
      };
    });
    expect(marked.changed).not.toBe(marked.scroller);
  });
});
