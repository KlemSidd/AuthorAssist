import { expect, test } from "./fixtures";
import { openUniverse } from "./helpers";
import { installMockTauri } from "./mock-tauri.js";

test("outline arrows, home, end, and typeahead move between rows", async ({ page }) => {
  await openUniverse(page);
  const outline = page.getByTestId("books-outline");
  const novel = outline.getByRole("treeitem", { name: "Novel", exact: true });
  // A click opens the document and moves focus to the editor. Keyboard roving
  // starts from the row itself.
  await novel.focus();
  await expect(novel).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(outline.getByRole("treeitem", { name: "Title Page", exact: true })).toBeFocused();
  await page.keyboard.press("End");
  await expect(outline.getByRole("treeitem", { name: "Low tide", exact: true })).toBeFocused();
  await page.keyboard.press("Home");
  await expect(novel).toBeFocused();
  await page.keyboard.press("h");
  await expect(outline.getByRole("treeitem", { name: "Harbor night", exact: true })).toBeFocused();
});

test("settings rail arrows move to the next section", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings");
  const rail = page.getByRole("navigation", { name: "Settings" });
  const llm = rail.getByRole("button", { name: "LLM", exact: true });
  await llm.focus();
  await page.keyboard.press("ArrowDown");
  await expect(rail.getByRole("button", { name: "Sync", exact: true })).toBeFocused();
});

test("workspace arrows move between Books and Compendium", async ({ page }) => {
  await openUniverse(page);
  const books = page.getByRole("tab", { name: "Editor", exact: true });
  await books.focus();
  await page.keyboard.press("ArrowRight");
  const compendium = page.getByRole("tab", { name: "Compendium", exact: true });
  await expect(compendium).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId("compendium-outline")).toBeVisible();
});
