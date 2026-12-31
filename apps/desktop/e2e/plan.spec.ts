import { expect, test } from "./fixtures";
import { chooseOption, editorContent, openUniverse } from "./helpers";

test.describe("snowflake plan view", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("the Start dialog offers your own method, which starts an empty ladder you fill", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    const dialog = page.getByTestId("plan-start-dialog");
    await expect(dialog).toContainText("Plan this work with the Snowflake method");
    await expect(page.getByTestId("plan-start-step-sentence")).toBeVisible();
    await page.getByTestId("plan-start-method-custom").click();
    await expect(dialog).toContainText("Your own ladder");
    await expect(page.getByTestId("plan-start-step-sentence")).toHaveCount(0);
    await expect(page.getByTestId("plan-start-confirm")).toBeEnabled();
    await page.getByTestId("plan-start-confirm").click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId("plan-progress")).toHaveText("0 of 0 steps done");
    await page.getByTestId("plan-edit").click();
    await page.getByTestId("plan-add-name").fill("Theme");
    await page.getByTestId("plan-add").click();
    await expect(page.getByTestId("plan-ladder").getByTestId("plan-step-x-theme")).toContainText("Theme");

    // Your aim for the step, and a check from the closed list (WM7, WM10).
    const aim = page.getByTestId("plan-aim-x-theme");
    await aim.fill("What the harbor costs the people who keep it");
    await aim.press("Enter");
    await page.getByTestId("plan-test-nonempty-x-theme").click();
    await page.getByTestId("plan-edit-dialog").getByRole("button", { name: "Done" }).click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-x-theme").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("What the harbor costs the people who keep it");
    await expect(page.getByTestId("plan-checks")).toContainText("You asked for this step to have something written.");
  });

  test("Save as my default starts the next plan from your version, or as shipped", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await page.getByTestId("plan-edit").click();
    await page.getByTestId("plan-save-default").click();
    await expect(page.getByTestId("plan-edit-notice")).toContainText("Saved as your default for new Snowflake plans");
    await page.getByTestId("plan-remove").click();
    await page.getByTestId("plan-remove-yes").click();
    await page.getByTestId("plan-start").click();
    await expect(page.getByTestId("plan-start-saved")).toBeVisible();
    await expect(page.getByTestId("plan-start-saved-note")).toBeVisible();
    await expect(page.getByTestId("plan-start-sizing")).toHaveCount(0);
    await page.getByTestId("plan-start-saved").click();
    await expect(page.getByTestId("plan-start-sizing")).toBeVisible();
  });

  test("start a plan, write step 1, mark steps in any order, and see Review after going back", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    const empty = page.getByTestId("plan-empty");
    await expect(empty).toContainText("Planning works without an AI model");
    await page.getByTestId("plan-start").click();

    const dialog = page.getByTestId("plan-start-dialog");
    await expect(dialog).toContainText("Sized for a novel");
    await expect(page.getByTestId("plan-start-step-narratives")).not.toHaveAttribute("data-pressed", "");
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await expect(dialog).toBeHidden();

    const ladder = page.getByTestId("plan-ladder");
    await expect(page.getByTestId("plan-progress")).toHaveText("0 of 9 steps done");
    await expect(page.getByTestId("plan-off")).toContainText("Scene narratives");

    // The first step's note opens under its step bar.
    const bar = page.getByTestId("plan-step-bar");
    await expect(bar).toContainText("Step 1 of 9");
    await expect(bar).toContainText("One sentence");
    await expect(page.getByTestId("plan-checks")).toContainText("Nothing written yet.");

    // Step 2 can be marked done before step 1 (SD10).
    await ladder.getByTestId("plan-step-paragraph").click();
    await expect(bar).toContainText("One paragraph");
    await page.getByTestId("plan-mark-done").click();
    await expect(page.getByTestId("plan-progress")).toHaveText("1 of 9 steps done");

    // Going back: editing step 1 marks step 2 for Review, never locks it.
    await ladder.getByTestId("plan-step-sentence").click();
    await expect(bar).toContainText("One sentence");
    await editorContent(page).click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type("A harbor navigator who hears drowned ships must guide one last run.");
    await expect(page.getByTestId("plan-checks")).toContainText("No character names", { timeout: 10_000 });
    await expect(ladder.getByTestId("plan-step-paragraph")).toContainText("Review");

    await ladder.getByTestId("plan-step-paragraph").click();
    await expect(page.getByTestId("plan-checks")).toContainText("One sentence changed since you marked this done.");
    await page.getByTestId("plan-what-changed").click();
    const changed = page.getByTestId("plan-changed-sentence");
    await expect(changed).toContainText("A harbor navigator who hears drowned ships");
    await expect(changed).toContainText("Not in this universe's history");
    await page.getByTestId("plan-changed-dialog").getByRole("button", { name: "Close" }).click();
    await page.getByTestId("plan-mark-done").click();
    await expect(ladder.getByTestId("plan-step-paragraph")).not.toContainText("Review");

    // The switch is remembered on this device.
    await page.getByTestId("nav-mode-outline").click();
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await page.getByTestId("nav-mode-plan").click();
    await expect(ladder).toBeVisible();
  });

  test("the writer can rename, reorder, add, turn off, ignore checks, and remove the plan", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    const ladder = page.getByTestId("plan-ladder");
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");

    // Ignore a check for this work, then bring it back.
    await editorContent(page).click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type("One. Two. Three.");
    await expect(page.getByTestId("plan-checks")).toContainText("3 sentences", { timeout: 10_000 });
    await page.getByTestId("plan-ignore-sentence.one").click();
    await expect(page.getByTestId("plan-checks")).not.toContainText("3 sentences");
    await page.getByTestId("plan-ignored-toggle").click();
    await expect(page.getByTestId("plan-ignored")).toContainText("3 sentences");

    await page.getByTestId("plan-edit").click();
    const dialog = page.getByTestId("plan-edit-dialog");
    const name = dialog.getByRole("textbox", { name: "Name of One sentence" });
    await name.fill("Logline");
    await name.press("Enter");
    await expect(ladder.getByTestId("plan-step-sentence")).toContainText("Logline");
    await dialog.getByRole("button", { name: "Move Logline down" }).click();
    await expect(ladder.locator("[role=option]").first()).toContainText("One paragraph");
    await page.getByTestId("plan-add-name").fill("Theme");
    await page.getByTestId("plan-add").click();
    await expect(ladder.getByTestId("plan-step-x-theme")).toContainText("Theme");
    await dialog.getByRole("button", { name: "Done" }).click();

    // A custom step opens its own note.
    await ladder.getByTestId("plan-step-x-theme").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("A step you added to your plan.");

    // Removing the plan keeps the notes.
    await page.getByTestId("plan-edit").click();
    await page.getByTestId("plan-remove").click();
    await page.getByTestId("plan-remove-yes").click();
    await expect(page.getByTestId("plan-empty")).toBeVisible();
    await page.getByTestId("nav-mode-outline").click();
    await expect(page.getByTestId("books-outline")).toContainText("Plan");
  });

  test("the character step lives on Compendium sheets, per work", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await expect(page.getByTestId("plan-start-cast")).toBeVisible();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-characters").click();

    // The character step stays in the plan. A name opens that sheet.
    await expect(page.getByTestId("plan-step-bar")).toContainText("Characters");
    await expect(page.getByTestId("plan-step-bar")).toContainText("Step 3 of 9");
    await expect(page.getByRole("tab", { name: "Editor", exact: true })).toHaveAttribute("aria-selected", "true");
    await page.getByTestId("plan-cast-test").click();
    const fields = page.getByTestId("snowflake-fields");
    await expect(fields).toContainText("Snowflake · The Wake");
    await expect(page.getByTestId("snowflake-in-cast")).toHaveAttribute("aria-checked", "true");
    await expect(page.getByTestId("plan-cast-chip")).toHaveText("Plan: Step 3 · 0 / 1");
    await expect(page.getByTestId("cast-fill-test")).toHaveAttribute("aria-label", "Plan: not started");

    for (const [key, value] of [
      ["storySentence", "A test character wants out."],
      ["motivation", "Freedom"],
      ["goal", "Leave the harbor"],
      ["conflict", "The guild"],
    ]) {
      await page.getByTestId(`snowflake-${key}`).fill(value);
    }
    await expect(page.getByTestId("plan-cast-chip")).toHaveText("Plan: Step 3 · 1 / 1", { timeout: 10_000 });
    await expect(page.getByTestId("cast-fill-test")).toHaveAttribute("aria-label", "Plan: step 3 fields filled");

    // The sheet gets this work's section for the longer steps.
    await page.getByTestId("snowflake-add-section").click();
    await expect(editorContent(page)).toContainText("Snowflake · The Wake");
    await expect(page.getByTestId("snowflake-add-section")).toBeHidden();

    // Leaving the cast keeps the fields.
    await page.getByTestId("snowflake-in-cast").click();
    await expect(page.getByTestId("plan-cast-chip")).toBeHidden();
    await expect(page.getByTestId("snowflake-goal")).toHaveValue("Leave the harbor");
  });

  test("a Misbelief sheet is complete when the story has no false belief", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-method-misbelief").click();
    await expect(page.getByTestId("plan-start-dialog")).toContainText("Plan this work from a false belief");
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-characters").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("Belief sheet");
    await expect(page.getByTestId("plan-step-bar")).toContainText("Step 1 of 3");
    await page.getByTestId("plan-cast-test").click();
    const fields = page.getByTestId("snowflake-fields");
    await expect(fields).toContainText("Misbelief · The Wake");
    await expect(page.getByTestId("snowflake-major")).toHaveCount(0);
    await expect(page.getByTestId("plan-cast-chip")).toHaveText("Plan: Step 1 · 0 / 1");
    // A flat arc is a complete answer, with no belief written (WM14).
    await chooseOption(page.getByTestId("misbelief-arc"), "no false belief");
    await expect(page.getByTestId("plan-cast-chip")).toHaveText("Plan: Step 1 · 1 / 1", { timeout: 10_000 });
    await expect(page.getByTestId("cast-fill-test")).toHaveAttribute("aria-label", "Plan: step 1 fields filled");
  });

  test("Discovery starts a log, with tentpoles off, and recommends Revision on a draft", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-method-discovery").click();
    await expect(page.getByTestId("plan-start-dialog")).toContainText("Keep a discovery log");
    await expect(page.getByTestId("plan-start-recommend-revision")).toBeVisible();
    await expect(page.getByTestId("plan-start-step-scenes")).not.toHaveAttribute("data-pressed", "");
    await page.getByTestId("plan-start-confirm").click();
    await expect(page.getByTestId("plan-progress")).toHaveText("0 of 1 steps done");
    await expect(page.getByTestId("plan-off")).toContainText("Tentpoles");
    await expect(page.getByTestId("plan-step-bar")).toContainText("Discovery log");
  });

  test("Shape marks a preset's turns on the scene list, and any plan can drop it", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-method-shape").click();
    await page.getByTestId("plan-start-shape-four-part").click();
    await expect(page.getByTestId("plan-start-shape-help")).toContainText("see the first two differently");
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("Turn list");
    await expect(page.getByTestId("plan-step-shape")).toContainText("see the first two differently");
    const grid = page.getByTestId("plan-scene-grid");
    await page.getByTestId("plan-add-row").click();
    await expect(grid.getByRole("columnheader", { name: "Turn" })).toBeVisible();
    await chooseOption(page.getByTestId("plan-cell-turn-0"), "Recontextualize");
    await page.getByTestId("plan-edit").click();
    await chooseOption(page.getByTestId("plan-shape"), "");
    await page.getByTestId("plan-edit-dialog").getByRole("button", { name: "Done" }).click();
    // The mark you made is kept, as an ordinary column; the preset's choices and help go.
    await expect(page.getByTestId("plan-cell-turn-0")).toHaveCount(0);
    await expect(grid.getByRole("textbox", { name: "turn of row 1" })).toHaveValue("Recontextualize");
    await expect(page.getByTestId("plan-step-shape")).toHaveCount(0);
  });

  test("Ask the coach opens a Snowflake session that follows the step", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("One sentence");
    await page.getByTestId("plan-ask-coach").click();
    await expect(page.getByTestId("story-kind").filter({ visible: true }).first()).toHaveText("Snowflake");
    await expect(page.getByTestId("story-plan-level").filter({ visible: true }).first()).toContainText(
      "Queue plan changes",
    );
    // The Compendium has its own switch, which starts at Talk only in a coach session.
    const visible = (id: string) => page.getByTestId(id).filter({ visible: true }).first();
    await expect(visible("story-compendium-level")).toHaveText("Talk only");
    // This work's own setting wins, one area at a time.
    await page.evaluate(async () => {
      const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } })
        .__TAURI_INTERNALS__.invoke;
      const cur = (await invoke("universe_current")) as { universe: { id: string; books: { id: string }[] } };
      const key = `${cur.universe.id}/${cur.universe.books[0]!.id}`;
      await invoke("agent_grants_set", {
        surface: "panel",
        store: { application: {}, universes: {}, books: { [key]: { Compendium: "read" } } },
      });
    });
    await expect(visible("story-compendium-level")).toContainText("Compendium changes are off in");
    await expect(visible("story-plan-level")).toHaveText("Queue plan changes");
    // Moving to another step keeps the same coach session, now on that step.
    await page.getByTestId("plan-ladder").getByTestId("plan-step-paragraph").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("One paragraph");
    await expect
      .poll(() => page.evaluate(() => (window as unknown as { __snowflakePlans: () => unknown[] }).__snowflakePlans()))
      .toEqual(["paragraph"]);
  });

  test("the scene list is a grid, and Build outline adds scenes you can undo", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    const ladder = page.getByTestId("plan-ladder");
    await ladder.getByTestId("plan-step-scenes").click();
    const grid = page.getByTestId("plan-scene-grid");
    await expect(grid).toContainText("No scenes yet");

    await page.getByTestId("plan-add-row").click();
    await expect(page.getByTestId("plan-row-0")).toBeVisible();
    const title = grid.getByRole("textbox", { name: "Scene 1" });
    await title.fill("The seizure");
    await title.press("Enter");
    const chapter = grid.getByRole("textbox", { name: "Chapter of row 1" });
    await chapter.fill("Harbor");
    await chapter.press("Enter");
    const what = grid.getByRole("textbox", { name: "What happens in row 1" });
    await what.fill("The guild impounds the boat.");
    await what.press("Enter");
    await expect(grid.getByRole("textbox", { name: "Scene 1" })).toHaveValue("The seizure");

    // Source shows the same rows as plain text.
    await page.getByTestId("scene-view-source").click();
    await expect(editorContent(page)).toContainText("The seizure");
    await page.getByTestId("scene-view-grid").click();

    await page.getByTestId("plan-build").click();
    const dialog = page.getByTestId("plan-build-dialog");
    await expect(page.getByTestId("plan-build-items")).toContainText("The seizure");
    await page.getByTestId("plan-build-confirm").click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId("plan-built")).toHaveText("Built 1 scene.");

    await page.getByTestId("nav-mode-outline").click();
    await expect(page.getByTestId("books-outline")).toContainText("The seizure");
    await page.getByTestId("nav-mode-plan").click();
    await ladder.getByTestId("plan-step-scenes").click();
    await page.getByTestId("plan-undo-build").click();
    await expect(page.getByTestId("plan-undo-build")).toBeHidden();
    await page.getByTestId("nav-mode-outline").click();
    await expect(page.getByTestId("books-outline")).not.toContainText("The seizure");
  });

  test("a failed save stops a scene-list edit and keeps the typed text", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-scenes").click();
    await page.getByTestId("scene-view-source").click();
    const editor = editorContent(page);
    await expect(editor).toContainText("Scene list");
    await editor.click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type("Keptword");
    await page.evaluate(() => {
      (window as unknown as { __aaFailWrites?: boolean }).__aaFailWrites = true;
    });
    try {
      await page.getByTestId("scene-view-grid").click();
      await page.getByTestId("plan-add-row").click();
      await expect(
        page.getByTestId("plan-ladder").getByText("Save the open document before changing the scene list."),
      ).toBeVisible();
      await page.getByTestId("scene-view-source").click();
      await expect(editorContent(page)).toContainText("Keptword");
    } finally {
      await page.evaluate(() => {
        (window as unknown as { __aaFailWrites?: boolean }).__aaFailWrites = false;
      });
    }
  });

  test("a failed save on the scene grid is announced before export", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-step1").click();
    await page.getByTestId("plan-start-confirm").click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-scenes").click();
    await page.getByTestId("scene-view-source").click();
    const editor = editorContent(page);
    await expect(editor).toContainText("Scene list");
    await editor.click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.type("Keptword");
    await page.evaluate(() => {
      (window as unknown as { __aaFailWrites?: boolean }).__aaFailWrites = true;
    });
    try {
      await page.getByTestId("scene-view-grid").click();
      await page.getByRole("button", { name: "File", exact: true }).click();
      await page.getByRole("menuitem", { name: "Export…", exact: true }).click();
      await expect(page.getByTestId("window-error")).toContainText(
        "Save the open document before exporting.",
      );
      await expect(page.getByTestId("export-overlay")).toHaveCount(0);
    } finally {
      await page.evaluate(() => {
        (window as unknown as { __aaFailWrites?: boolean }).__aaFailWrites = false;
      });
    }
  });

  test("a work in progress can start from its outline, with rows linked to scenes", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await expect(page.getByTestId("plan-start-draft")).toContainText("This work already has a draft");
    await expect(page.getByTestId("plan-start-outline")).toHaveAttribute("aria-checked", "true");
    await page.getByTestId("plan-start-confirm").click();
    // Starting from the outline opens the scene list, one linked row per scene.
    await expect(page.getByTestId("plan-step-bar")).toContainText("Scene list");
    await expect(page.getByTestId("plan-scene-grid")).toContainText("Harbor night");
    await expect(page.getByTestId("plan-link-0")).toContainText("linked");
    await expect(page.getByTestId("plan-vs-draft")).toBeVisible();
    // Summarize from the draft sends the turn. The draft is packed in Rust;
    // the mock answers and queues the note for Accept.
    await page.getByTestId("plan-ladder").getByTestId("plan-step-sentence").click();
    await page.getByTestId("plan-summarize").click();
    await expect(page.getByTestId("story-kind").filter({ visible: true }).first()).toHaveText("Snowflake");
    await expect(page.getByTestId("story-turn").filter({ visible: true }).last()).toContainText(
      "A harbor navigator guides one last run.",
    );
    await expect(page.getByTestId("story-queued").filter({ visible: true })).toContainText(
      "Accept it in the Inbox",
    );
    await expect(page.getByTestId("story-composer").filter({ visible: true }).first()).toHaveValue("");
    const sent = await page.evaluate(
      () =>
        (
          window as unknown as {
            __AA_LAST_STORY_SEND__?: {
              intent?: string;
              levels?: Record<string, string>;
              attachments?: unknown[];
            };
          }
        ).__AA_LAST_STORY_SEND__,
    );
    expect(sent?.intent).toBe("summarize");
    // The coach queues the plan note and leaves the Compendium alone.
    expect(sent?.levels).toEqual({ Compendium: "read", Planning: "propose" });
    expect(sent?.attachments).toEqual([]);
    await page.getByTestId("story-review-patch").click();
    await expect(page.getByTestId("assistant-tab-inbox")).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("inbox-dock")).toContainText("One sentence from the draft");
    // Review opens the queued note over the editor. Leave it before the scene list.
    await page.getByRole("button", { name: "Back to editor" }).click();
    await page.getByTestId("plan-ladder").getByTestId("plan-step-scenes").click();
    await page.getByTestId("plan-row-0").getByRole("button", { name: "Actions for row 1" }).click();
    await page.getByRole("menuitem", { name: "Unlink from its scene" }).click();
    await expect(page.getByTestId("plan-link-0")).toContainText("new");
  });

  test("a Revision map imports the draft and marks rows without touching scenes", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-method-revision").click();
    const dialog = page.getByTestId("plan-start-dialog");
    await expect(dialog).toContainText("Map this draft for revision");
    await expect(page.getByTestId("plan-start-outline")).toHaveAttribute("aria-checked", "true");
    await page.getByTestId("plan-start-confirm").click();
    await expect(page.getByTestId("plan-step-bar")).toContainText("Scene map");
    const grid = page.getByTestId("plan-scene-grid");
    await expect(grid).toContainText("Harbor night");
    await expect(grid.getByRole("columnheader", { name: "Mark" })).toBeVisible();
    await expect(grid.getByRole("columnheader", { name: "What changes" })).toBeVisible();
    await chooseOption(page.getByTestId("plan-cell-mark-0"), "cut");
    await expect(page.getByTestId("plan-cell-mark-0")).toHaveAttribute("data-value", "cut");
    // A cut mark is a note: the scene stays in the outline.
    await expect(page.getByTestId("plan-link-0")).toContainText("linked");
    await expect(page.getByTestId("story-kind")).toHaveCount(0);
  });

  test("start fresh from a draft makes a new version that reuses scenes", async ({ page }) => {
    await page.getByTestId("nav-mode-plan").click();
    await page.getByTestId("plan-start").click();
    await page.getByTestId("plan-start-fresh").click();
    const dialog = page.getByTestId("plan-fresh-dialog");
    await expect(dialog).toContainText("only read, never changed");
    await expect(page.getByTestId("plan-fresh-title")).toHaveValue("The Wake (second draft)");
    await expect(dialog).toContainText("with a copy of its manuscript");
    await page.getByTestId("plan-fresh-confirm").click();
    await expect(page.getByTestId("plan-version-of")).toHaveText("New version of “The Wake”");
    // The new version holds a copy of the manuscript, title page retitled.
    await page.getByTestId("nav-mode-outline").click();
    const outline = page.getByTestId("books-outline");
    await expect(outline.getByRole("treeitem", { name: /The Wake \(second draft\)/ }).first()).toBeVisible();
    await expect(outline.getByRole("treeitem", { name: /Harbor night/ })).toBeVisible();
    await page.getByTestId("nav-mode-plan").click();

    await page.getByTestId("plan-ladder").getByTestId("plan-step-scenes").click();
    await page.getByTestId("plan-add-row").click();
    await expect(page.getByTestId("plan-left-behind")).toContainText("Left behind: 4 first-draft scenes");
    await page.getByTestId("plan-row-0").getByRole("button", { name: "Actions for row 1" }).click();
    await page.getByRole("menuitem", { name: "Reuse a scene from the first draft…" }).click();
    await page.getByTestId("plan-reuse-dialog").getByRole("option", { name: "Harbor night" }).click();
    await page.getByTestId("plan-reuse-confirm").click();
    await expect(page.getByTestId("plan-source-0")).toHaveText("Harbor night · copy text");
    await expect(page.getByTestId("plan-left-behind")).toContainText("Left behind: 3 first-draft scenes");
  });

  test("Plan the next work opens New work placed after this one, with a plan", async ({ page }) => {
    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByRole("menuitem", { name: "Plan the next work in the series…" }).click();
    const dialog = page.getByTestId("new-work-dialog");
    await expect(page.getByTestId("new-work-place")).toContainText("After The Wake");
    await expect(page.getByTestId("new-work-plan")).toHaveAttribute("aria-checked", "true");
    await page.getByTestId("new-work-title").fill("Salt and Iron");
    await dialog.getByRole("button", { name: "Create" }).click();
    await expect(page.getByTestId("plan-start-dialog")).toBeVisible();
    const place = await page.evaluate(() => (window as unknown as { __lastPlace: unknown }).__lastPlace);
    expect(place).toMatchObject({ after: "the-wake" });
  });

  test("New work can start a plan", async ({ page }) => {
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "New work…" }).click();
    await page.getByTestId("new-work-title").fill("Salt and Iron");
    await page.getByTestId("new-work-plan").click();
    await page.getByRole("button", { name: "Create" }).click();
    await expect(page.getByTestId("plan-start-dialog")).toBeVisible();
  });
});
