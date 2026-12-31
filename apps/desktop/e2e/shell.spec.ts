import { expect, test } from "./fixtures";
import { openUniverse } from "./helpers";
import { installMockTauri } from "./mock-tauri.js";

test("writing window still shows the book outline", async ({ page }) => {
  await openUniverse(page);
  const outline = page.getByTestId("books-outline");
  await expect(outline).toBeVisible();
  await expect(outline).toContainText("The Wake");
  await expect(outline.getByRole("treeitem", { name: "Title", exact: true })).toHaveCount(0);
  await expect(outline.getByRole("treeitem", { name: "Chapter", exact: true })).toHaveCount(0);
  await expect(outline.getByRole("button", { name: "New chapter", exact: true })).toBeVisible();
  await expect(outline.locator(".kind")).toHaveCount(0);
});

const panes: [string, string][] = [
  ["?aaWindow=settings", "Settings"],
  ["?aaWindow=diagnostics", "Diagnostics"],
  ["?aaWindow=sync-config", "Sync"],
  ["?aaWindow=export", "Export"],
  ["?aaWindow=import", "Import"],
  ["?aaWindow=work-settings&pane=the-wake", "Work settings"],
];

for (const [query, heading] of panes) {
  test(`${heading} window does not render the book outline`, async ({ page }) => {
    await page.addInitScript(installMockTauri);
    await page.goto(`/${query}`);
    await expect(page.getByRole("heading", { name: heading, exact: true })).toBeVisible();
    await expect(page.getByTestId("books-outline")).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Library" })).toHaveCount(0);
  });
}
