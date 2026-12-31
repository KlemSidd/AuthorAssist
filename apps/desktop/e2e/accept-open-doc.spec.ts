import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";

test.describe("Accept updates an open document", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
  });

  test("a clean editor shows the accepted text", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    await dock.getByRole("button", { name: "Add lantern in Harbor night." }).waitFor();
    await dock.getByRole("button", { name: "Accept", exact: true }).first().click();
    await expect(editorContent(page)).toContainText("A lantern swung.");
    await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
  });

  test("unsaved edits get a choice, and Keep my edits keeps them", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    await editorContent(page).getByText("The tide pulled at the pilings").click();
    await page.keyboard.press("End");
    await page.keyboard.type(" Gulls cried.");
    await dock.getByRole("button", { name: "Accept", exact: true }).first().click();
    await expect(page.getByTestId("editor-conflict")).toBeVisible();
    await page.getByTestId("editor-keep-mine").click();
    await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
    await expect(editorContent(page)).toContainText("Gulls cried.");
  });

  test("Use the disk version drops the unsaved edits", async ({ page }) => {
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    await editorContent(page).getByText("The tide pulled at the pilings").click();
    await page.keyboard.press("End");
    await page.keyboard.type(" Gulls cried.");
    await dock.getByRole("button", { name: "Accept", exact: true }).first().click();
    await expect(page.getByTestId("editor-conflict")).toBeVisible();
    await page.getByTestId("editor-use-disk").click();
    await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
    await expect(editorContent(page)).toContainText("A lantern swung.");
    await expect(editorContent(page)).not.toContainText("Gulls cried.");
  });

  test("a pending autosave and later keystrokes stay off the conflict", async ({ page }) => {
    const scene = "books/the-wake/content/ccccccccccccc.nwd";
    await page.getByRole("button", { name: /^Inbox/ }).click();
    const dock = page.getByTestId("inbox-dock");
    await editorContent(page).getByText("The tide pulled at the pilings").click();
    await page.keyboard.press("End");
    await page.clock.install();
    await page.keyboard.type(" Gulls cried.");
    await dock.getByRole("button", { name: "Accept", exact: true }).first().click();
    await expect(page.getByTestId("editor-conflict")).toBeVisible();
    await editorContent(page).click();
    await page.keyboard.press("End");
    await page.keyboard.type(" More.");
    await page.clock.fastForward(2000);
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            ((window as unknown as { __AA_ATTR_CHANGES__?: unknown[] }).__AA_ATTR_CHANGES__ ?? [])
              .length,
        ),
      )
      .toBe(0);
    await expect(page.locator("p.error")).toHaveCount(0);
    await expect(page.getByTestId("editor-conflict")).toBeVisible();
    await page.getByTestId("editor-keep-mine").click();
    await expect(page.getByTestId("editor-conflict")).toHaveCount(0);
    await expect(editorContent(page)).toContainText("Gulls cried.");
    await expect(editorContent(page)).toContainText("More.");
    await expect(page.locator("p.error")).toHaveCount(0);
    const spans = await page.evaluate(
      (rel) =>
        (
          window as unknown as {
            __AA_ATTR_SPANS__?: Record<string, { source: string; start: number }[]>;
          }
        ).__AA_ATTR_SPANS__?.[rel] ?? [],
      scene,
    );
    expect(spans).toEqual([{ source: "imported", start: 0, end: expect.any(Number), checkedAgainstCompendium: false }]);
  });
});
