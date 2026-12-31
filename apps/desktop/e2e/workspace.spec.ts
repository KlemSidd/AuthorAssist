import { expect, test } from "./fixtures";
import { editorContent, openUniverse, switchWorkspace } from "./helpers";

test.describe("Books and Compendium workspaces", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("the writing window fills the viewport", async ({ page }) => {
    const status = page.locator("footer.status");
    await expect(status).toBeVisible();
    const box = await status.boundingBox();
    const viewport = page.viewportSize();
    expect(box).not.toBeNull();
    expect(viewport).not.toBeNull();
    expect(box!.y + box!.height).toBeGreaterThan(viewport!.height - 8);
  });

  test("a tall window keeps the status bar on the bottom", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 1100 });
    const file = page.getByRole("button", { name: "File", exact: true });
    const status = page.locator("footer.status");
    const desk = page.locator(".writing-surface");
    await expect(file).toBeVisible();
    const fileBox = await file.boundingBox();
    const statusBox = await status.boundingBox();
    const deskBox = await desk.boundingBox();
    const viewport = page.viewportSize();
    expect(fileBox).not.toBeNull();
    expect(statusBox).not.toBeNull();
    expect(deskBox).not.toBeNull();
    expect(viewport).not.toBeNull();
    expect(fileBox!.y).toBeLessThan(48);
    expect(statusBox!.y + statusBox!.height).toBeGreaterThan(viewport!.height - 8);
    expect(deskBox!.y + deskBox!.height).toBeGreaterThan(statusBox!.y - 8);
    expect(await page.evaluate(() => document.scrollingElement?.scrollTop ?? 0)).toBe(0);

    await page.setViewportSize({ width: 900, height: 560 });
    const shortStatus = await status.boundingBox();
    const shortFile = await file.boundingBox();
    const shortViewport = page.viewportSize();
    expect(shortStatus).not.toBeNull();
    expect(shortFile).not.toBeNull();
    expect(shortViewport).not.toBeNull();
    expect(shortFile!.y).toBeLessThan(48);
    expect(shortStatus!.y + shortStatus!.height).toBeGreaterThan(shortViewport!.height - 8);
  });

  test("an open scene shows story-time and keeps its text when a fact is opened", async ({
    page,
  }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const chrome = page.getByTestId("story-time");
    await expect(chrome).toBeVisible();
    await expect(chrome).toContainText("The Wake");
    await expect(chrome).toContainText("scene unknown");
    await expect(chrome).not.toContainText("scene 0");
    await expect(chrome).not.toContainText("scene 1");
    await expect(page.getByTestId("story-fact")).toHaveCount(0);
    await page.getByRole("button", { name: "Compendium, 1 entry" }).click();
    const fact = page.getByTestId("story-fact");
    await expect(fact).toContainText("test");
    await expect(fact).toContainText("character");
    await expect(fact).toContainText("home: the harbor");

    await editorContent(page).click();
    await page.keyboard.type(" Salt on the wind.");
    await fact.click();
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(page.locator(".doc-title")).toContainText("test");

    await switchWorkspace(page, "Editor");
    await expect(editorContent(page)).toContainText("Salt on the wind");
  });

  test("the outline and status bar show scene, chapter, act, and book totals", async ({ page }) => {
    const outline = page.getByTestId("books-outline");
    await expect(page.getByTestId("outline-book-words")).toHaveText("19 words");
    await expect(outline.getByRole("treeitem", { name: "Act One", exact: true }).locator("> .row-label .wc")).toHaveText(
      "3",
    );
    await expect(
      outline.getByRole("treeitem", { name: "Chapter 1", exact: true }).locator("> .row-label .wc"),
    ).toHaveText("11");

    await outline.getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(page.getByTestId("scene-words")).toHaveText("8 words");
    await expect(page.getByTestId("chapter-words")).toHaveText("11 in chapter");
    await expect(page.getByTestId("book-words")).toHaveText("19 in book");
    await expect(page.getByTestId("session-words")).toHaveCount(0);

    await editorContent(page).click();
    await page.keyboard.press("End");
    await page.keyboard.type(" Salt on the wind.");
    await expect(page.getByTestId("scene-words")).toHaveText("12 words");
    await expect(page.getByTestId("chapter-words")).toHaveText("15 in chapter");
    await expect(page.getByTestId("book-words")).toHaveText("23 in book");
    await expect(page.getByTestId("outline-book-words")).toHaveText("23 words");
    await expect(page.getByTestId("session-words")).toHaveText("+4 this session");

    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("outline-book-words")).toHaveCount(0);
    await switchWorkspace(page, "Editor");
    await expect(page.getByTestId("outline-book-words")).toHaveText("23 words");
  });

  test("the formatting toolbar wraps, toggles, and sets heading levels", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const bar = page.getByTestId("format-toolbar");
    await expect(bar).toBeVisible();
    // Source view: this test reads the markup the toolbar writes.
    await page.getByTestId("look-source").click();
    const content = editorContent(page);
    await expect(content).toContainText("The tide pulled");

    await content.getByText("The tide pulled at the pilings.").dblclick();
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+End");
    await bar.getByRole("button", { name: "Bold" }).click();
    await expect(content).toContainText("**The tide pulled at the pilings.**");
    await bar.getByRole("button", { name: "Bold" }).click();
    await expect(content).not.toContainText("**");

    await page.keyboard.press("ControlOrMeta+i");
    await expect(content).toContainText("_The tide pulled at the pilings._");
    await page.keyboard.press("ControlOrMeta+i");
    await expect(content).not.toContainText("_The");

    await content.getByText("Harbor night").click();
    const pick = bar.getByRole("combobox", { name: "Heading level" });
    await expect(pick).toContainText("Title page");
    await pick.click();
    await page.getByRole("option", { name: "Chapter" }).click();
    await expect(content).toContainText("## Harbor night");
    await expect(content).not.toContainText("# # Harbor");
    await expect(pick).toContainText("Chapter");

    await page.getByRole("button", { name: "Edit", exact: true }).click();
    await page.getByRole("menuitem", { name: "Scene heading" }).click();
    await expect(content).toContainText("### Harbor night");

    await page.keyboard.press("ControlOrMeta+Alt+0");
    await expect(content).not.toContainText("# Harbor night");
  });

  test("Show sources tints text the writer did not type and names where it came from", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const content = editorContent(page);
    await expect(content).toContainText("The tide pulled");
    await expect(page.getByTestId("scene-sources")).toContainText("38% written here");
    await expect(content.locator(".aa-src")).toHaveCount(0);

    const toggle = page.getByTestId("show-sources");
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    const llm = content.locator(".aa-src-tooling-llm");
    await expect(llm).toHaveText("The tide pulled");
    await expect(llm).toHaveAttribute("title", "AI, accepted · Check · checked against the Compendium · patch pat_e2e");
    await expect(content.locator(".aa-src-boilerplate").first()).toContainText("Harbor night");
    const legend = page.getByTestId("sources-legend");
    await expect(legend).toContainText("AI, accepted");
    await expect(legend).toContainText("Template");

    // Typing inside accepted text: the new word is the writer's own and stays unpainted.
    await llm.click();
    await page.keyboard.press("Home");
    for (let i = 0; i < 4; i += 1) {
      await page.keyboard.press("ArrowRight");
    }
    await page.keyboard.type("salt ");
    await expect(content).toContainText("The salt tide pulled");
    await expect(content.locator(".aa-src-tooling-llm").first()).not.toContainText("salt");
    await expect(page.getByTestId("scene-sources")).toContainText("44% written here");

    await toggle.click();
    await expect(content.locator(".aa-src")).toHaveCount(0);
    await expect(legend).toHaveCount(0);
  });

  test("Formatted view never shows markup, even on the cursor line, and Source shows it all", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    const content = editorContent(page);
    const heading = content.locator(".cm-line").first();
    const body = content.locator(".cm-line").nth(2);
    await expect(page.getByTestId("look-formatted")).toHaveAttribute("aria-pressed", "true");

    // A freshly opened scene has its cursor on the heading: the hashes stay hidden.
    await expect(heading).toHaveText("Harbor night");
    await expect(heading).toHaveClass(/aa-fmt-h1/);

    // Bolding the line under the cursor shows bold text, never the markers.
    await body.click();
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+End");
    await page.keyboard.press("ControlOrMeta+b");
    await expect(body).toHaveText("The tide pulled at the pilings.");
    await expect(body.locator(".aa-fmt-b")).toHaveText("The tide pulled at the pilings.");

    // The cursor on the heading still shows it formatted.
    await heading.click();
    await expect(heading).toHaveText("Harbor night");

    await page.getByTestId("look-source").click();
    await expect(page.getByTestId("look-source")).toHaveAttribute("aria-pressed", "true");
    await expect(body).toHaveText("**The tide pulled at the pilings.**");
    await body.click();
    await expect(heading).toHaveText("# Harbor night");

    await page.getByTestId("look-formatted").click();
    await expect(heading).toHaveText("Harbor night");
  });

  test("the attribution report shows words by source for the book, chapters, and scenes", async ({ page }) => {
    await page.getByRole("button", { name: "Tools", exact: true }).click();
    await page.getByRole("menuitem", { name: "Attribution report" }).click();
    const panel = page.getByTestId("attribution-report");
    await expect(panel).toBeVisible();
    const book = page.getByTestId("report-book");
    await expect(book).toContainText("19 words");
    await expect(book.locator('li[data-source="tooling-llm"]')).toContainText("AI, accepted");
    await expect(book.locator('li[data-source="tooling-llm"]')).toContainText("3 · 16%");
    await expect(book.locator('li[data-source="tooling-llm"]')).toContainText("50% unchanged");
    await expect(book.locator('li[data-source="user"]')).toContainText("Written here");
    await expect(book).toContainText("words are in scenes this computer has not opened yet");
    await expect(page.getByTestId("report-row-bbbbbbbbbbbbb")).toContainText("11");
    await expect(page.getByTestId("report-row-ccccccccccccc")).toContainText("38% written here");
    await expect(panel).not.toContainText("tooling-llm");
    await expect(panel).not.toContainText(".nwd");

    await page.getByTestId("report-row-ccccccccccccc").getByRole("button", { name: "Harbor night" }).click();
    await expect(panel).toHaveCount(0);
    await expect(editorContent(page)).toContainText("The tide pulled");

    await page.getByTestId("show-sources").click();
    const outline = page.getByTestId("books-outline");
    await expect(
      outline.getByRole("treeitem", { name: "Chapter 1", exact: true }).locator("> .row-label .row-sources"),
    ).toBeVisible();
  });

  test("find in book lists a hit and the document find stays", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await page.getByRole("button", { name: "Edit" }).click();
    await expect(page.getByRole("menuitem", { name: "Find", exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    await page.getByTestId("book-find").fill("pilings");
    await page.getByTestId("book-find").press("Enter");
    const hit = page.getByTestId("book-find-results").getByRole("button");
    await expect(hit).toContainText("books/the-wake/content/ccccccccccccc.nwd:3");
    await expect(hit).toContainText("pilings");
    await hit.click();
    await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
  });

  test("opens a book scene in the CodeMirror editor", async ({ page }) => {
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByTestId("books-outline")).toContainText("The Wake");
    await expect(page.getByTestId("books-outline")).toContainText("Harbor night");
    await expect(page.getByTestId("compendium-outline")).toHaveCount(0);

    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(page.getByTestId("editor")).toContainText("Harbor night");
    await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
    await editorContent(page).click();
    await page.keyboard.type(" Salt on the wind.");
    await expect(editorContent(page)).toContainText("Salt on the wind");
  });

  test("Compendium tab replaces the novel outline", async ({ page }) => {
    await expect(page.getByTestId("books-outline")).toContainText("The Wake");

    await switchWorkspace(page, "Compendium");

    await expect(page.getByTestId("books-outline")).toHaveCount(0);
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(page.getByTestId("compendium-outline")).toContainText("Characters");
    await expect(page.getByTestId("compendium-outline")).toContainText("test");
    await expect(page.getByTestId("compendium-outline")).not.toContainText("The Wake");
    await expect(page.getByTestId("compendium-outline")).not.toContainText("Harbor night");
    await expect(page.getByTestId("editor").getByRole("button", { name: "Workshop", exact: true })).toHaveCount(0);
  });

  test("clicking a character opens the book editor and editable fields", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("compendium-inspector")).toHaveCount(0);

    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();

    await expect(page.getByTestId("editor")).toContainText("test");
    await expect(page.getByTestId("editor")).not.toContainText("Select a sheet");
    await expect(editorContent(page).locator(".cm-line").first()).toHaveText("test");
    await expect(editorContent(page).locator(".cm-line").first()).toHaveClass(/aa-fmt-h\d/);
    await editorContent(page).click();
    await page.keyboard.type(" Navigator of the Wake.");
    await expect(editorContent(page)).toContainText("Navigator of the Wake");

    const inspector = page.getByTestId("compendium-inspector");
    await expect(inspector).toBeVisible();
    await expect(inspector.getByLabel("Name")).toHaveValue("test");
    await expect(inspector.getByText("Short fields")).toBeVisible();
    await inspector.getByPlaceholder("key").fill("age");
    await inspector.getByPlaceholder("value").fill("34");
    await inspector.getByRole("button", { name: "Add field" }).click();
    const ageRow = inspector.locator(".row", { hasText: "age" });
    await expect(ageRow).toBeVisible();
    await expect(ageRow.locator("input")).toHaveValue("34");
    await ageRow.locator("input").fill("35");
    await expect(ageRow.locator("input")).toHaveValue("35");
    await expect(inspector.getByText("Image description")).toBeVisible();
  });

  test("creating a character opens it for editing", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    page.once("dialog", (dialog) => {
      void dialog.accept("Mara Sen");
    });
    await page
      .getByTestId("compendium-outline")
      .getByRole("button", { name: "New character", exact: true })
      .click();

    await expect(page.getByTestId("compendium-outline")).toContainText("Mara Sen");
    await expect(page.getByTestId("editor")).toContainText("Mara Sen");
    // Formatted view: the new sheet's heading shows without its hash.
    await expect(editorContent(page).locator(".cm-line").first()).toHaveText("Mara Sen");
    await expect(editorContent(page).locator(".cm-line").first()).toHaveClass(/aa-fmt-h1/);
    await expect(page.getByTestId("compendium-inspector").getByLabel("Name")).toHaveValue("Mara Sen");
  });

  test("Workshop opens in the assistant and does not use the 3% Earth example", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await expect(page.getByText(/3%\s*larger/)).toHaveCount(0);

    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Workshop…" }).click();
    const panel = page.getByTestId("assistant-panel");
    await expect(panel.getByTestId("story-kind")).toHaveText("Workshop");
    await expect(page.getByText(/3%\s*larger/)).toHaveCount(0);
    await expect(panel.getByTestId("story-composer")).toBeVisible();
    await expect(panel.getByTestId("story-attachment")).toHaveCount(0);
    await expect(page.getByTestId("workshop-pop")).toHaveCount(0);
  });
});
