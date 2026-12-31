import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";
import { installMockTauri } from "./mock-tauri.js";

test("a misspelling is underlined and adding it clears the mark", async ({ page }) => {
  await openUniverse(page);
  await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
  const editor = editorContent(page);
  await editor.click();
  await page.keyboard.type(" teh");
  const mark = page.locator(".cm-spelling");
  await expect(mark).toHaveText("teh");
  await mark.hover();
  await page.getByRole("button", { name: "Add to dictionary" }).click();
  await expect(mark).toHaveCount(0);
});

test("universe settings keep a personal word and the dialect", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=universe");
  await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
  const spelling = page.getByRole("checkbox", { name: "Spelling underlines" });
  await expect(spelling).toBeChecked();
  await page.getByLabel("English").click();
  await page.getByRole("option", { name: "British", exact: true }).click();
  await expect(page.getByText("Spelling saved.")).toBeVisible();
  await page.getByPlaceholder("One word").fill("blaster");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "blaster" })).toBeVisible();
  await page.getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("listitem")).toHaveCount(0);
});
