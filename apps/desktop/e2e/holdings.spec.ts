import { expect, test } from "./fixtures";
import { type Locator } from "@playwright/test";
import { openUniverse } from "./helpers";

/** An expanded treeitem's box includes its children. Hit the row, not the center. */
function rightClickRow(scope: Locator, name: string) {
  return scope
    .getByRole("treeitem", { name, exact: true })
    .locator("> .row-label")
    .click({ button: "right" });
}

test.describe("universe holdings", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("the holdings dialog traps focus and Escape returns to the scene", async ({ page }) => {
    const scene = page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ });
    await scene.click();
    await scene.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Set aside" }).click();
    const dialog = page.getByTestId("holdings-dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByLabel("Stack name")).toBeFocused();
    for (let step = 0; step < 4; step += 1) {
      await page.keyboard.press("Tab");
      await expect(dialog.locator(":focus")).toHaveCount(1);
    }
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(scene).toBeFocused();
  });

  test("Cancel closes the holdings dialog and returns to the scene", async ({ page }) => {
    const scene = page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ });
    await scene.click();
    await scene.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Set aside" }).click();
    const dialog = page.getByTestId("holdings-dialog");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(scene).toBeFocused();
  });

  test("sets a scene aside into a new collection", async ({ page }) => {
    const outline = page.getByTestId("books-outline");
    await outline.getByRole("treeitem", { name: /Harbor night/ }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Set aside" }).click();
    const dialog = page.getByTestId("holdings-dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText("No story-time facts change.");
    await dialog.getByLabel("Stack name").fill("Cuts");
    await dialog.getByRole("button", { name: "Set aside" }).click();

    await expect(page.getByTestId("book-the-wake")).not.toContainText("Harbor night");
    const holdings = page.getByTestId("holdings");
    await expect(holdings).toContainText("Cuts");
    await expect(holdings).toContainText("Harbor night");
    await expect(holdings).toContainText("Tide against the pilings");
    await expect(page.getByTestId("book-board")).not.toContainText("Harbor night");
  });

  test("makes a book from a holdings collection", async ({ page }) => {
    const holdings = page.getByTestId("holdings");
    await holdings.click({ button: "right" });
    await page.getByRole("menuitem", { name: "New stack" }).click();
    let dialog = page.getByTestId("holdings-dialog");
    await dialog.getByLabel("Name").fill("Shorts");
    await dialog.getByRole("button", { name: "Create", exact: true }).click();
    await expect(holdings.getByRole("treeitem", { name: "Shorts" })).toBeVisible();

    for (const name of ["One", "Two", "Three"]) {
      await rightClickRow(holdings, "Shorts");
      await page.getByRole("menuitem", { name: "New snippet" }).click();
      dialog = page.getByTestId("holdings-dialog");
      await dialog.getByLabel("Name").fill(name);
      await dialog.getByRole("button", { name: "Create", exact: true }).click();
      await expect(holdings.getByRole("treeitem", { name })).toBeVisible();
    }

    const shorts = holdings.getByRole("treeitem", { name: "Shorts" });
    await shorts.evaluate((el) => el.scrollIntoView({ block: "center" }));
    await rightClickRow(holdings, "Shorts");
    await page.getByRole("menuitem", { name: "New book from stack" }).click();
    dialog = page.getByTestId("holdings-dialog");
    await expect(dialog.getByLabel("Book title")).toHaveValue("Shorts");
    await dialog.getByRole("button", { name: "Create book" }).click();

    const book = page.getByTestId("book-shorts");
    await expect(book).toContainText("One");
    await expect(book).toContainText("Two");
    await expect(book).toContainText("Three");
    await expect(book).toContainText("Shorts");
    await expect(holdings).not.toContainText("One");
    await expect(holdings).not.toContainText("Two");
    await expect(holdings).not.toContainText("Three");
    await expect(holdings.getByRole("treeitem", { name: "Shorts" })).toHaveCount(0);
    await expect(page.getByTestId("book-the-wake")).toHaveCount(0);
    await page.getByTestId("other-books").getByRole("button", { name: "The Wake" }).click();
    await expect(page.getByTestId("book-the-wake")).toContainText("Harbor night");
    await expect(page.getByTestId("book-shorts")).toHaveCount(0);
    await expect(page.getByTestId("other-books").getByRole("button", { name: "Shorts" })).toBeVisible();
  });
});
