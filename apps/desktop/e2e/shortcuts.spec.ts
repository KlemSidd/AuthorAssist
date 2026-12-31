import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";

test.describe("Shortcut map", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("an app chord runs outside the editor, and the editor keeps undo and find", async ({ page }) => {
    await page.getByRole("button", { name: "Edit" }).click();
    const undo = page.getByRole("menuitem", { name: "Undo", exact: true });
    await expect(undo).toBeVisible();
    await expect(undo).toContainText("Ctrl+Z");
    await expect(page.getByRole("menuitem", { name: "Redo", exact: true })).toContainText("Ctrl+Y");
    await expect(page.getByRole("menuitem", { name: "Find", exact: true })).toContainText("Ctrl+F");
    await page.keyboard.press("Escape");
    await expect(undo).toHaveCount(0);

    await page.getByRole("button", { name: "View" }).click();
    await expect(page.getByRole("menuitem", { name: "Focus", exact: true })).toBeVisible();
    await page.locator(".universe-name").click();
    await expect(page.getByRole("menuitem", { name: "Focus", exact: true })).toHaveCount(0);

    await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Editor" }).focus();
    await expect(page.getByTestId("inbox-dock")).toBeHidden();
    await page.keyboard.press("Control+3");
    await expect(page.getByTestId("inbox-dock")).toBeVisible();

    const editor = editorContent(page);
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editor.click();
    await page.keyboard.insertText("Zed");
    await expect(editor).toContainText("Zed");
    await page.keyboard.press("Control+z");
    await expect(editor).not.toContainText("Zed");
    await page.keyboard.press("Control+f");
    await expect(page.getByTestId("editor").locator(".cm-panel")).toBeVisible();
  });

  test("arrow keys move in Tools, typeahead finds Settings, and Escape returns focus", async ({ page }) => {
    const tools = page.getByRole("button", { name: "Tools" });
    await tools.click();
    const menu = page.getByTestId("tools-menu");
    await page.keyboard.press("ArrowDown");
    await expect(menu.getByRole("menuitem", { name: "Extract", exact: true })).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(menu.getByRole("menuitem", { name: "Check", exact: true })).toBeFocused();
    // "s" alone also matches "Start fresh from this draft…"; typeahead takes "se".
    await page.keyboard.type("se");
    await expect(menu.getByRole("menuitem", { name: "Settings…", exact: true })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(tools).toBeFocused();
    await expect(menu).toBeHidden();
  });

  test("a bar menu item stays tall enough to tap on a narrow window", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 800 });
    await page.getByRole("button", { name: "File" }).click();
    const item = page.getByRole("menuitem", { name: "New work…", exact: true });
    await expect(item).toBeVisible();
    const box = await item.boundingBox();
    expect(box?.height ?? 0).toBeGreaterThanOrEqual(36);
  });

  test("the command palette runs the same Focus and Inbox actions", async ({ page }) => {
    const palette = page.getByTestId("command-palette");
    await page.keyboard.press("Control+k");
    await expect(palette).toBeVisible();
    await expect(palette.getByRole("option", { name: "Undo", exact: true })).toBeDisabled();
    await expect(palette.getByRole("option", { name: "Get latest" })).toHaveCount(0);
    await expect(palette.getByRole("option", { name: "Save to remote" })).toHaveCount(0);
    await expect(palette.getByRole("option", { name: "Focus", exact: true })).toContainText("Ctrl+\\");
    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden();

    const editor = editorContent(page);
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editor.click();
    await expect(editor).toBeFocused();
    await page.keyboard.press("Control+k");
    await expect(palette.getByRole("combobox", { name: "Search commands" })).toBeFocused();
    await expect(palette.getByRole("option", { name: "Undo", exact: true })).toBeEnabled();
    await expect(palette.getByRole("option", { name: "Undo", exact: true })).toContainText("Ctrl+Z");
    await expect(palette.getByRole("option", { name: "Find", exact: true })).toContainText("Ctrl+F");
    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden();
    await expect(editor).toBeFocused();

    await page.keyboard.press("Control+k");
    await palette.getByRole("combobox", { name: "Search commands" }).fill("inbox");
    await palette.getByRole("option", { name: "Inbox", exact: true }).click();
    await expect(palette).toBeHidden();
    await expect(page.getByTestId("inbox-dock")).toBeVisible();

    await page.getByRole("button", { name: "View" }).click();
    await page.getByRole("menuitem", { name: /^Inbox/ }).click();
    await expect(page.getByTestId("inbox-dock")).toBeHidden();

    await page.keyboard.press("Control+k");
    await palette.getByRole("option", { name: "Focus", exact: true }).click();
    await expect(palette).toBeHidden();
    await expect(page.getByTestId("books-outline")).toBeHidden();
    await page.getByRole("button", { name: "Focus", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeVisible();

    await page.keyboard.press("Control+k");
    await palette.getByRole("option", { name: "Sync actions", exact: true }).click();
    await expect(palette).toBeHidden();
    await expect(page.getByRole("button", { name: "Get latest" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Save to remote" })).toBeVisible();
  });

  test("the bar shows the map's chord, and Escape dismisses only the hint", async ({ page }) => {
    const sync = page.getByRole("button", { name: "Sync: Off" });
    await sync.hover();
    const hint = page.getByRole("tooltip");
    await expect(hint).toContainText("Ctrl+Shift+S");
    await expect(sync).toHaveAttribute("aria-keyshortcuts", "Control+Shift+S");
    await expect(sync).toHaveAccessibleName("Sync: Off");

    for (let i = 0; i < 30 && !(await sync.evaluate((el) => el === document.activeElement)); i += 1) {
      await page.keyboard.press("Tab");
    }
    await expect(sync).toBeFocused();
    await expect(hint).toContainText("Ctrl+Shift+S");
    await page.keyboard.press("Escape");
    await expect(hint).toBeHidden();
    await expect(sync).toBeFocused();
    await expect(page.getByRole("button", { name: "Get latest" })).toHaveCount(0);

    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const board = page.getByTestId("back-to-board");
    await board.hover();
    await expect(page.getByRole("tooltip")).toContainText("Ctrl+4");
    await expect(board).toHaveAccessibleName("Board");
    await page.keyboard.press("Escape");

    await page.getByRole("button", { name: "View" }).click();
    await expect(page.getByRole("menuitem", { name: "Editor", exact: true })).toContainText("Ctrl+1");
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menuitem", { name: "Editor", exact: true })).toHaveCount(0);

    const books = page.getByRole("tab", { name: "Editor", exact: true });
    for (let i = 0; i < 30 && !(await books.evaluate((el) => el === document.activeElement)); i += 1) {
      await page.keyboard.press("Tab");
    }
    await expect(books).toBeFocused();
    await expect(page.getByRole("tooltip")).toContainText("Ctrl+1");
    await expect(books).toHaveAccessibleName("Editor");
    await page.keyboard.press("Escape");

    await page.getByRole("button", { name: "Sync: Off" }).click();
    await expect(page.getByRole("button", { name: "Get latest" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("button", { name: "Get latest" })).toHaveCount(0);

    await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("heading", { name: "Library" })).toHaveCount(0);
  });
});

test.describe("narrow bar", () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 800 } });

  test("a tap still runs Inbox and the label stays", async ({ page }) => {
    await openUniverse(page);
    await expect(page.getByRole("tab", { name: "Editor", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Inbox/ })).toBeVisible();
    await page.getByRole("button", { name: /^Inbox/ }).tap();
    await expect(page.getByTestId("inbox-dock")).toBeVisible();
    await expect(page.getByRole("tooltip")).toHaveCount(0);
  });
});
