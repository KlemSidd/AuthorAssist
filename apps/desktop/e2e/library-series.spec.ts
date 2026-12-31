import { expect, test } from "./fixtures";
import type { Page } from "@playwright/test";
import { installMockTauri } from "./mock-tauri.js";

const extraBooks = [
  { id: "harbor-glass", slug: "harbor-glass", title: "Harbor Glass", order: 2, path: "books/harbor-glass" },
  { id: "night-pilings", slug: "night-pilings", title: "Night Pilings", order: 3, path: "books/night-pilings" },
];

async function titlesOn(page: Page, testId: string) {
  return page.getByTestId(testId).locator("button.cover").allTextContents();
}

async function bookMenu(page: Page, bookId: string) {
  await page.getByTestId(`library-book-${bookId}`).getByRole("button", { name: "Book actions" }).click();
}

test.describe("library: series shelves", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript((books) => {
      window.__aaExtraBooks = books;
      window.__aaSeries = [{ id: "s-harbor", name: "Harbor", bookIds: ["the-wake", "harbor-glass"] }];
    }, extraBooks);
    await page.addInitScript(installMockTauri);
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
    await expect(page.getByTestId("library-series-s-harbor")).toBeVisible();
  });

  test("a book with no series sits on its own shelf under the series", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    expect(await titlesOn(page, "library-series-s-harbor")).toEqual(["The Wake", "Harbor Glass"]);
    await expect(ember.getByText("No series", { exact: true })).toBeVisible();
    await expect(ember.getByRole("button", { name: "Night Pilings", exact: true })).toBeVisible();
    await expect(page.locator("body")).not.toContainText("s-harbor");
  });

  test("add a series, then put a book on it", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    await ember.getByRole("button", { name: "New series…" }).click();
    const form = page.getByTestId("library-rename");
    await expect(form).toContainText("New series name");
    await form.getByRole("textbox").fill("Inland");
    await form.getByRole("button", { name: "Add series" }).click();
    await expect(form).toHaveCount(0);
    const inland = ember.locator(".shelf").filter({ hasText: "Inland" });
    await expect(inland).toContainText("Put a book here from its ⋯ menu.");

    await bookMenu(page, "night-pilings");
    await page.getByRole("menuitem", { name: "Put on “Inland”" }).click();
    await expect(inland.getByRole("button", { name: "Night Pilings", exact: true })).toBeVisible();
    await expect(ember.getByText("No series", { exact: true })).toHaveCount(0);
  });

  test("rename a series keeps its books", async ({ page }) => {
    await page.getByTestId("library-series-s-harbor").getByRole("button", { name: "Series actions" }).click();
    await page.getByRole("menuitem", { name: "Rename series…" }).click();
    const form = page.getByTestId("library-rename");
    await expect(form).toContainText("Name of the series “Harbor”");
    await form.getByRole("textbox").fill("Harbor Lights");
    await form.getByRole("button", { name: "Rename" }).click();
    const shelf = page.getByTestId("library-series-s-harbor");
    await expect(shelf).toContainText("Harbor Lights");
    expect(await titlesOn(page, "library-series-s-harbor")).toEqual(["The Wake", "Harbor Glass"]);
  });

  test("reorder on a shelf changes shelf order only", async ({ page }) => {
    await bookMenu(page, "harbor-glass");
    await expect(page.getByRole("menuitem", { name: "Move later on shelf" })).toBeDisabled();
    await page.getByRole("menuitem", { name: "Move earlier on shelf" }).click();
    await expect
      .poll(() => titlesOn(page, "library-series-s-harbor"))
      .toEqual(["Harbor Glass", "The Wake"]);
    expect(await page.evaluate(() => window.__lastBookOrders)).toEqual([
      ["the-wake", 1],
      ["harbor-glass", 2],
      ["night-pilings", 3],
    ]);
  });

  test("take a book off its series", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    await bookMenu(page, "the-wake");
    await page.getByRole("menuitem", { name: "Take off “Harbor”" }).click();
    await expect.poll(() => titlesOn(page, "library-series-s-harbor")).toEqual(["Harbor Glass"]);
    const loose = ember.locator(".shelf").filter({ hasText: "No series" });
    await expect(loose.getByRole("button", { name: "The Wake", exact: true })).toBeVisible();
  });

  test("remove a series keeps its books in the universe", async ({ page }) => {
    const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
    let message = "";
    page.once("dialog", (dialog) => {
      message = dialog.message();
      void dialog.accept();
    });
    await page.getByTestId("library-series-s-harbor").getByRole("button", { name: "Series actions" }).click();
    await page.getByRole("menuitem", { name: "Remove series…" }).click();
    await expect(page.getByTestId("library-series-s-harbor")).toHaveCount(0);
    expect(message).toContain("Harbor");
    expect(message).toContain("Its books stay");
    for (const title of ["The Wake", "Harbor Glass", "Night Pilings"]) {
      await expect(ember.getByRole("button", { name: title, exact: true })).toBeVisible();
    }
  });
});

test("a bookcase with no books still takes a new series", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  const glass = page.getByRole("listitem").filter({ hasText: "Glass River" });
  await expect(glass.getByRole("button", { name: /Glass River/ })).toBeVisible();
  await expect(glass.getByRole("button", { name: "New series…" })).toBeVisible();
  await glass.getByRole("button", { name: "New series…" }).click();
  await expect(page.getByTestId("library-rename")).toContainText("New series name");
});
