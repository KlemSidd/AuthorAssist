import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";

const harborGlass = {
  id: "harbor-glass",
  slug: "harbor-glass",
  title: "Harbor Glass",
  order: 2,
  path: "books/harbor-glass",
};

test.describe("library: rename and remove a book", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript((extra) => {
      window.__aaExtraBooks = [extra];
    }, harborGlass);
    await page.addInitScript(installMockTauri);
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  });

  test("every cover offers Rename and Remove", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    await page.getByTestId("library-book-the-wake").getByRole("button", { name: "Book actions" }).click();
    await expect(page.getByRole("menuitem", { name: "Rename…" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Remove…" })).toBeVisible();
    await page.keyboard.press("Escape");
    const lantern = page.getByRole("listitem").filter({ hasText: "Lantern Market" });
    await expect(lantern.getByTestId("library-book-salt-ledger").getByRole("button", { name: "Book actions" })).toBeVisible();
  });

  test("rename from the Library changes the shelf and the outline", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    await page.getByTestId("library-book-harbor-glass").getByRole("button", { name: "Book actions" }).click();
    await page.getByRole("menuitem", { name: "Rename…" }).click();
    const form = page.getByTestId("library-rename");
    await expect(form).toContainText("Title of “Harbor Glass”");
    await expect(form).toContainText("folder and documents stay");
    await form.getByRole("textbox").fill("Harbor of Glass");
    await form.getByRole("button", { name: "Rename" }).click();
    await expect(form).toHaveCount(0);
    // The Library stays up over the universe it opened to do the work.
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
    await expect(ember.getByRole("button", { name: "Harbor of Glass" })).toBeVisible();
    await expect(ember.getByRole("button", { name: "Harbor Glass", exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: /^Back to/ }).click();
    await expect(page.locator("body")).toContainText("Harbor of Glass");
    expect(await page.evaluate(() => window.__lastBookRename)).toEqual({
      bookId: "harbor-glass",
      title: "Harbor of Glass",
    });
  });

  test("remove names the book, deletes only it, and keeps the window on another book", async ({
    page,
  }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    let message = "";
    page.once("dialog", (dialog) => {
      message = dialog.message();
      void dialog.accept();
    });
    await page.getByTestId("library-book-the-wake").getByRole("button", { name: "Book actions" }).click();
    await page.getByRole("menuitem", { name: "Remove…" }).click();
    await expect(ember.getByRole("button", { name: "The Wake", exact: true })).toHaveCount(0);
    expect(message).toContain("The Wake");
    expect(message).toContain("files will be deleted");
    await expect(ember.getByRole("button", { name: "Harbor Glass", exact: true })).toBeVisible();
    await page.getByRole("button", { name: /^Back to/ }).click();
    await expect(page.getByTestId("book-the-wake")).toHaveCount(0);
    await expect(page.getByTestId("book-harbor-glass")).toBeVisible();
  });

  test("dismissing the confirm keeps the book and opens nothing", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    page.once("dialog", (dialog) => void dialog.dismiss());
    await page.getByTestId("library-book-the-wake").getByRole("button", { name: "Book actions" }).click();
    await page.getByRole("menuitem", { name: "Remove…" }).click();
    await expect(ember.getByRole("button", { name: "The Wake", exact: true })).toBeVisible();
    await expect(page.getByRole("tablist", { name: "Workspace" })).toHaveCount(0);
  });

  test("a locked target universe leaves the open universe in place", async ({ page }) => {
    await page
      .getByRole("listitem")
      .filter({ hasText: "Ember Sea" })
      .getByRole("button", { name: "The Wake", exact: true })
      .click();
    await expect(page.getByTestId("book-the-wake")).toBeVisible();
    await page.evaluate(() => {
      window.__aaLockOpen = true;
    });
    await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
    page.once("dialog", (dialog) => void dialog.accept());
    await page
      .getByTestId("library-book-salt-ledger")
      .getByRole("button", { name: "Book actions" })
      .click();
    await page.getByRole("menuitem", { name: "Remove…" }).click();
    await expect(page.getByRole("alert").filter({ hasText: "locked" }).first()).toBeVisible();
    await page.getByRole("button", { name: /^Back to/ }).click();
    await expect(page.getByTestId("book-the-wake")).toBeVisible();
  });

  test("Escape in the rename field cancels it and keeps the Library", async ({ page }) => {
    await page
      .getByTestId("library-book-the-wake")
      .getByRole("button", { name: "Book actions" })
      .click();
    await page.getByRole("menuitem", { name: "Rename…" }).click();
    const form = page.getByTestId("library-rename");
    await form.getByRole("textbox").fill("Not saved");
    await form.getByRole("textbox").press("Escape");
    await expect(form).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
    await expect(page.getByRole("button", { name: "The Wake", exact: true })).toBeVisible();
  });
});
