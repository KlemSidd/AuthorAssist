import { expect, test } from "./fixtures";
import { openUniverse } from "./helpers";

test.describe("remove book", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("right-click on the book removes it from the universe", async ({ page }) => {
    page.once("dialog", (dialog) => {
      expect(dialog.message()).toContain("The Wake");
      void dialog.accept();
    });
    await page.getByTestId("book-the-wake").locator(".nav-label").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Remove book" }).click();
    await expect(page.getByTestId("book-the-wake")).toHaveCount(0);
    await expect(page.getByTestId("books-outline")).toContainText("This universe starts with a book.");
  });
});
