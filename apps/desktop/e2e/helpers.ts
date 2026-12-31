import { expect, type Locator, type Page } from "@playwright/test";
import { installMockTauri } from "./mock-tauri.js";

export async function openUniverse(page: Page) {
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  await page
    .getByRole("listitem")
    .filter({ hasText: "Ember Sea" })
    .getByRole("button", { name: "The Wake" })
    .click();
  await expect(page.getByRole("tablist", { name: "Workspace" })).toBeVisible();
}

export async function switchWorkspace(
  page: Page,
  name: "Editor" | "Compendium" | "Story chat",
) {
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name }).click();
}

export function editorContent(page: Page) {
  return page.getByTestId("editor").locator(".cm-content").filter({ visible: true });
}

export async function createCompendium(page: Page, kind: "Character" | "Location" | "Object" | "Lore", name: string) {
  page.once("dialog", (dialog) => {
    void dialog.accept(name);
  });
  await page
    .getByTestId("compendium-outline")
    .getByRole("button", { name: `New ${kind.toLowerCase()}`, exact: true })
    .click();
  await expect(page.getByTestId("compendium-outline")).toContainText(name);
}

/** Picks a value in a ChoiceSelect (an SDK select): opens the trigger, then presses that option. */
export async function chooseOption(trigger: Locator, value: string) {
  await trigger.click();
  // The list this trigger opened, not a list another select is still closing.
  const list = await trigger.getAttribute("aria-controls");
  expect(list).toBeTruthy();
  await trigger.page().locator(`[id="${list}"] [role="option"][data-value="${value}"]`).click();
  await expect(trigger.page().locator(`[id="${list}"]`)).toBeHidden();
  await expect(trigger).toHaveAttribute("data-value", value);
}

/** Open the docked panel's Context section (it starts closed so the thread has the height). */
export async function openContext(scope: Locator) {
  const trigger = scope.getByTestId("story-section-context").locator('[data-slot="collapsible-trigger"], button').first();
  if ((await trigger.getAttribute("aria-expanded")) !== "true") await trigger.click();
  await expect(trigger).toHaveAttribute("aria-expanded", "true");
}
