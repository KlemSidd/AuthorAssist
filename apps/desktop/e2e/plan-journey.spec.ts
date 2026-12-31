import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";

/**
 * The Snowflake ladder, in order and out of order. Character steps stay in
 * the plan so the writer can select them again after steps that have notes.
 */
test.describe("snowflake step journey", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
  });

  test("every step can be selected, and a character step stays in the plan", async ({ page }) => {
    const ladder = page.getByTestId("plan-ladder");
    const bar = page.getByTestId("plan-step-bar");
    const editorTab = page.getByRole("tab", { name: "Editor", exact: true });
    const compendiumTab = page.getByRole("tab", { name: "Compendium", exact: true });

    const notes = [
      ["sentence", "One sentence", "Step 1 of 9"],
      ["paragraph", "One paragraph", "Step 2 of 9"],
      ["page", "One-page synopsis", "Step 4 of 9"],
      ["four-pages", "Four-page synopsis", "Step 6 of 9"],
    ] as const;

    for (const [id, label, position] of notes) {
      await ladder.getByTestId(`plan-step-${id}`).click();
      await expect(editorTab).toHaveAttribute("aria-selected", "true");
      await expect(bar).toContainText(label);
      await expect(bar).toContainText(position);
      await expect(ladder.getByTestId(`plan-step-${id}`)).toHaveAttribute("data-selected", "");
      await expect(editorContent(page)).toBeVisible();
      await expect(page.getByTestId("plan-cast")).toHaveCount(0);
    }

    const characters = [
      ["characters", "Characters", "Step 3 of 9"],
      ["character-synopses", "Character synopses", "Step 5 of 9"],
      ["charts", "Character charts", "Step 7 of 9"],
    ] as const;

    for (const [id, label, position] of characters) {
      await ladder.getByTestId(`plan-step-${id}`).click();
      await expect(editorTab).toHaveAttribute("aria-selected", "true");
      await expect(compendiumTab).toHaveAttribute("aria-selected", "false");
      await expect(bar).toContainText(label);
      await expect(bar).toContainText(position);
      await expect(page.getByTestId("plan-cast")).toBeVisible();
      await expect(page.getByTestId("plan-cast-test")).toBeVisible();
      await expect(ladder.getByTestId(`plan-step-${id}`)).toHaveAttribute("data-selected", "");
    }

    await ladder.getByTestId("plan-step-scenes").click();
    await expect(bar).toContainText("Scene list");
    await expect(bar).toContainText("Step 8 of 9");
    await expect(page.getByTestId("plan-scene-grid")).toBeVisible();
    await expect(page.getByTestId("plan-cast")).toHaveCount(0);

    // Step 4 still opens its note after the character steps.
    await ladder.getByTestId("plan-step-page").click();
    await expect(bar).toContainText("One-page synopsis");
    await expect(editorContent(page)).toBeVisible();

    // Step 3 can be selected again, opened, and resumed.
    await ladder.getByTestId("plan-step-characters").click();
    await expect(bar).toContainText("Characters");
    await expect(bar).toContainText("Step 3 of 9");
    await expect(editorTab).toHaveAttribute("aria-selected", "true");
    await page.getByTestId("plan-cast-test").click();
    await expect(page.getByTestId("snowflake-fields")).toBeVisible();
    await expect(compendiumTab).toHaveAttribute("aria-selected", "true");
    await page.getByTestId("plan-cast-chip").click();
    await expect(editorTab).toHaveAttribute("aria-selected", "true");
    await expect(bar).toContainText("Characters");
    await expect(ladder.getByTestId("plan-step-characters")).toHaveAttribute("data-selected", "");

    await page.getByTestId("plan-mark-done").click();
    await expect(ladder.getByTestId("plan-step-characters")).toContainText("Done");
    await page.getByTestId("plan-next").click();
    await expect(bar).toContainText("One-page synopsis");
    await page.getByTestId("plan-prev").click();
    await expect(bar).toContainText("Characters");
    await expect(editorTab).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("plan-cast")).toBeVisible();

    // Next from the paragraph enters the character step without leaving the editor.
    await ladder.getByTestId("plan-step-paragraph").click();
    await expect(bar).toContainText("One paragraph");
    await page.getByTestId("plan-next").click();
    await expect(bar).toContainText("Characters");
    await expect(bar).toContainText("Step 3 of 9");
    await expect(editorTab).toHaveAttribute("aria-selected", "true");

    // Narratives is off for a novel until the writer turns it on.
    await expect(page.getByTestId("plan-off")).toContainText("Scene narratives");

    await ladder.getByTestId("plan-step-draft").click();
    await expect(page.getByTestId("plan-build-dialog")).toBeVisible();
    await page.getByTestId("plan-build-dialog").getByRole("button", { name: "Cancel" }).click();
    await expect(page.getByTestId("plan-build-dialog")).toBeHidden();
    await ladder.getByTestId("plan-step-sentence").click();
    await expect(bar).toContainText("One sentence");
    await expect(editorContent(page)).toBeVisible();
  });
});
