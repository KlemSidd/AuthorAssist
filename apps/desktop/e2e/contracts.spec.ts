import { expect, test } from "./fixtures";
import { createCompendium, editorContent, openUniverse, switchWorkspace } from "./helpers";

test.describe("writing-window contracts", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("Compendium then Books restores the novel outline without reopening the universe", async ({
    page,
  }) => {
    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await switchWorkspace(page, "Editor");
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByTestId("books-outline")).toContainText("The Wake");
    await expect(page.getByTestId("compendium-outline")).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Library" })).toHaveCount(0);
  });

  test("switching to Compendium with a scene open still replaces the book tree", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(editorContent(page)).toContainText("The tide pulled");
    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("books-outline")).toHaveCount(0);
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(page.getByTestId("compendium-outline")).toContainText("Characters");
  });

  test("Location, Object, and Lore open as pages in the main editor", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    for (const [kind, name] of [
      ["Location", "Harbor"],
      ["Object", "Lantern"],
      ["Lore", "Tide law"],
    ] as const) {
      await createCompendium(page, kind, name);
      await expect(page.getByTestId("editor")).toContainText(name);
      await expect(editorContent(page).locator(".cm-line").first()).toHaveText(name);
      await expect(editorContent(page).locator(".cm-line").first()).toHaveClass(/aa-fmt-h\d/);
      await editorContent(page).click();
      await page.keyboard.type(" Note.");
      await expect(editorContent(page)).toContainText("Note.");
    }
  });

  test("inspector is absent until a sheet is open; name edits show in the outline", async ({
    page,
  }) => {
    await switchWorkspace(page, "Compendium");
    await expect(page.getByTestId("compendium-inspector")).toHaveCount(0);

    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    const inspector = page.getByTestId("compendium-inspector");
    await expect(inspector).toBeVisible();
    await expect(inspector.getByLabel("Name")).toHaveValue("test");
    await inspector.getByLabel("Name").fill("Mara Sen");
    await expect(page.locator(".doc-title")).toContainText("Mara Sen");
    await expect(page.getByTestId("compendium-outline")).toContainText("Mara Sen");
  });

  test("Workshop opens and closes without occupying the inspector", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    await expect(page.getByTestId("compendium-inspector")).toBeVisible();
    await expect(page.getByTestId("compendium-inspector").getByRole("button", { name: "Run workshop" })).toHaveCount(0);

    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Workshop…" }).click();
    const panel = page.getByTestId("assistant-panel");
    await expect(panel).toHaveAttribute("data-open", "true");
    await expect(panel.getByTestId("story-kind")).toHaveText("Workshop");
    await expect(page.getByTestId("compendium-inspector")).toBeVisible();
    await panel.getByRole("button", { name: "Hide assistant" }).click();
    await expect(panel).toHaveAttribute("data-open", "false");
    await expect(page.getByTestId("compendium-inspector")).toBeVisible();
  });

  test("unsaved scene text survives a Compendium round-trip", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editorContent(page).click();
    await page.keyboard.type(" Gulls overhead.");
    await expect(editorContent(page)).toContainText("Gulls overhead.");
    await switchWorkspace(page, "Compendium");
    await switchWorkspace(page, "Editor");
    await expect(editorContent(page)).toContainText("Gulls overhead.");
  });

  test("unsaved Compendium page text survives a Books round-trip", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    await editorContent(page).click();
    await page.keyboard.type(" Kept across workspaces.");
    await expect(editorContent(page)).toContainText("Kept across workspaces.");
    await switchWorkspace(page, "Editor");
    await switchWorkspace(page, "Compendium");
    await expect(editorContent(page)).toContainText("Kept across workspaces.");
  });

  test("creating a chapter opens it in the main editor", async ({ page }) => {
    page.once("dialog", (dialog) => {
      void dialog.accept("Chapter Two");
    });
    await page.getByTestId("books-outline").getByRole("button", { name: "New chapter", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toContainText("Chapter Two");
    await expect(page.getByTestId("editor")).toContainText("Chapter Two");
    await expect(editorContent(page).locator(".cm-line").first()).toHaveText("Chapter Two");
    await expect(editorContent(page).locator(".cm-line").first()).toHaveClass(/aa-fmt-h\d/);
  });

  test("Tools → Settings does not destroy the writing layout", async ({ page }) => {
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await page.getByRole("button", { name: "Tools" }).click();
    await page.getByRole("menuitem", { name: "Settings…", exact: true }).click();
    await expect(page.getByTestId("books-outline")).toBeVisible();
    const close = page.getByRole("button", { name: "Close" });
    if ((await close.count()) > 0) {
      await close.first().click();
    }
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByTestId("books-outline")).toContainText("The Wake");
  });

  test("Split here cuts the scene and adds a sibling in the outline", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editorContent(page).click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("\n\nAfter the tide.");
    await page.keyboard.press("Home");
    await page.getByRole("button", { name: "Edit" }).click();
    await page.getByRole("menuitem", { name: "Split here…" }).click();

    const pane = page.getByTestId("split-here");
    await expect(pane).toBeVisible();
    await expect(pane).toContainText("After the tide");
    await expect(pane.getByRole("radio", { name: "Scene" })).toBeChecked();
    await pane.getByRole("button", { name: "Split", exact: true }).click();

    await expect(page.getByTestId("books-outline")).toContainText("Scene");
    await expect(editorContent(page)).toContainText("After the tide");
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(editorContent(page)).not.toContainText("After the tide");
    const last = await page.evaluate("window.__lastItemSplit");
    expect(last).toMatchObject({ kind: "scene", name: "Scene" });
    expect(String(last.below)).toContain("After the tide");
  });

  test("Escape closes Export and returns focus to File", async ({ page }) => {
    const file = page.getByRole("button", { name: "File", exact: true });
    await file.click();
    await page.getByRole("menuitem", { name: "Export…", exact: true }).click();
    const overlay = page.getByTestId("export-overlay");
    await expect(overlay).toBeVisible();
    const dialog = page.getByRole("dialog").filter({ has: overlay });
    await expect(dialog).toBeVisible();
    for (let step = 0; step < 5; step += 1) {
      await page.keyboard.press("Tab");
      await expect
        .poll(() =>
          dialog.evaluate((el) => el === document.activeElement || el.contains(document.activeElement)),
        )
        .toBe(true);
    }
    await page.keyboard.press("Escape");
    await expect(overlay).toHaveCount(0);
    await expect(file).toBeFocused();
  });

  test("Escape closes Import and returns focus to File", async ({ page }) => {
    const file = page.getByRole("button", { name: "File", exact: true });
    await file.click();
    await expect(page.getByRole("menuitem", { name: "Publish…", exact: true })).toHaveCount(0);
    await page.getByRole("menuitem", { name: "Import…", exact: true }).click();
    const overlay = page.getByTestId("import-overlay");
    await expect(overlay).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(overlay).toHaveCount(0);
    await expect(file).toBeFocused();
  });

  test("Escape closes Split here and returns focus to Edit", async ({ page }) => {
    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await editorContent(page).click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("\n\nAfter the tide.");
    await page.keyboard.press("Home");
    const edit = page.getByRole("button", { name: "Edit", exact: true });
    await edit.click();
    await page.getByRole("menuitem", { name: "Split here…", exact: true }).click();
    const overlay = page.getByTestId("split-overlay");
    await expect(overlay).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(overlay).toHaveCount(0);
    await expect(edit).toBeFocused();
  });

  test("File → Export opens a window with formats and a folder control", async ({ page }) => {
    await page.getByRole("button", { name: "File" }).click();
    await expect(page.getByRole("button", { name: "Export book…" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Export universe…" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Export copies…" })).toHaveCount(0);
    await page.getByRole("menuitem", { name: "Export…" }).click();

    const pane = page.getByTestId("export");
    await expect(pane).toBeVisible();
    await expect(pane.getByRole("heading", { name: "Export" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "Markdown", exact: true })).toBeChecked();
    await expect(pane.getByRole("group", { name: "Format" })).toHaveText(
      /Markdown\s+Plain text\s+HTML\s+OpenDocument \(ODT\)\s+Word \(DOCX\)\s+Word for typesetting \(DOCX with named styles\)\s+IDML \(InDesign, Affinity Publisher, DesignCraft\)\s+Pandoc Markdown \(for Pandoc, LaTeX, or Typst\)\s+Standard manuscript\s+EPUB \(reading copy\)/,
    );
    await expect(pane.getByRole("radio", { name: "Plain text" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "HTML" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "OpenDocument (ODT)" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "Word (DOCX)" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "EPUB (reading copy)" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "Typesetting settings" })).toHaveCount(0);
    await expect(pane.getByLabel("ISBN")).toHaveCount(0);
    await expect(pane.getByRole("radio", { name: "Paperback interior" })).toHaveCount(0);
    await expect(pane.getByRole("radio", { name: "Paperback cover" })).toHaveCount(0);
    await expect(pane.getByRole("radio", { name: "Hardcover cover" })).toHaveCount(0);
    await expect(pane.getByLabel("Trim size")).toHaveCount(0);
    await expect(pane.getByLabel("Book size")).toHaveCount(0);
    await expect(pane).not.toContainText("Kindle");
    await expect(pane).not.toContainText("Ingram");
    await expect(pane.getByLabel("Folder")).toHaveValue("");
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toBeVisible();
    await expect(pane.getByRole("checkbox", { name: "The Wake" })).toBeVisible();
    await expect(pane.getByRole("checkbox", { name: /Harbor night/ })).toBeVisible();
    await expect(pane.getByRole("checkbox", { name: "test", exact: true })).toBeVisible();
    await expect(pane.getByRole("button", { name: "Export", exact: true })).toBeDisabled();

    // Word for typesetting takes manuscript only: no Compendium, no universe box.
    await pane.getByRole("radio", { name: /Word for typesetting/ }).check();
    await expect(pane.getByTestId("word-styled-hint")).toContainText("Chapter Title");
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toHaveCount(0);
    await expect(pane.getByRole("checkbox", { name: "test", exact: true })).toHaveCount(0);
    await expect(pane.getByRole("checkbox", { name: "The Wake" })).toBeVisible();
    await pane.getByRole("radio", { name: "Markdown", exact: true }).check();
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toBeVisible();

    await pane.getByRole("checkbox", { name: /Harbor night/ }).check();
    await expect(pane.getByRole("button", { name: "Export", exact: true })).toBeDisabled();

    await pane.getByRole("button", { name: "Choose folder…" }).click();
    await expect(pane.getByLabel("Folder")).toHaveValue("/tmp/ember-export");
    await pane.getByRole("radio", { name: "Markdown", exact: true }).check();
    await pane.getByRole("button", { name: "Export", exact: true }).click();

    await expect(pane).toContainText("Exported to");
    await expect(page.getByTestId("books-outline")).toBeVisible();
    await expect(page.getByTestId("books-outline")).toContainText("Harbor night");

    const last = await page.evaluate("window.__lastInterchangeExport");
    expect(last).toEqual({
      format: "md",
      dest: "/tmp/ember-export",
      keys: ["item:the-wake:ccccccccccccc"],
    });

    await pane.getByRole("radio", { name: "Word (DOCX)" }).check();
    await pane.getByRole("button", { name: "Export", exact: true }).click();
    const docx = await page.evaluate("window.__lastInterchangeExport");
    expect(docx).toMatchObject({ format: "docx", dest: "/tmp/ember-export" });

    // IDML: manuscript only, with a page size asked here and never stored.
    await pane.getByRole("radio", { name: /^IDML/ }).check();
    await expect(pane.getByTestId("idml-hint")).toContainText("one story in one text frame");
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toHaveCount(0);
    await expect(pane.getByRole("checkbox", { name: "test", exact: true })).toHaveCount(0);
    const width = pane.getByLabel("Page width (inches)");
    const height = pane.getByLabel("Page height (inches)");
    await expect(width).toHaveValue("6");
    await expect(height).toHaveValue("9");
    await width.fill("1");
    await expect(pane.getByTestId("idml-page-error")).toBeVisible();
    await expect(pane.getByRole("button", { name: "Export", exact: true })).toBeDisabled();
    await width.fill("5.5");
    await height.fill("8.5");
    await expect(pane.getByTestId("idml-page-error")).toHaveCount(0);
    await pane.getByRole("button", { name: "Export", exact: true }).click();
    const idml = await page.evaluate("window.__lastInterchangeExport");
    expect(idml).toEqual({
      format: "idml",
      dest: "/tmp/ember-export",
      keys: ["item:the-wake:ccccccccccccc"],
      page: { widthIn: 5.5, heightIn: 8.5 },
    });

    // Pandoc Markdown: one work, with lang and an optional subtitle asked here.
    await pane.getByRole("radio", { name: /^Pandoc Markdown/ }).check();
    await expect(pane.getByTestId("pandoc-hint")).toContainText("::: scene-break");
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toHaveCount(0);
    await expect(pane.getByRole("checkbox", { name: "test", exact: true })).toHaveCount(0);
    const language = pane.getByTestId("pandoc-language");
    await expect(language).toHaveValue("en");
    await language.fill("not a tag");
    await expect(pane.getByTestId("pandoc-language-error")).toBeVisible();
    await expect(pane.getByRole("button", { name: "Export", exact: true })).toBeDisabled();
    await language.fill("en-GB");
    await pane.getByTestId("pandoc-subtitle").fill("A Harbor Novel");
    await pane.getByRole("button", { name: "Export", exact: true }).click();
    const md = await page.evaluate("window.__lastInterchangeExport");
    expect(md).toEqual({
      format: "pandoc",
      dest: "/tmp/ember-export",
      keys: ["item:the-wake:ccccccccccccc"],
      language: "en-GB",
      subtitle: "A Harbor Novel",
    });
  });

  test("File → Export offers a book's notes, off until ticked", async ({ page }) => {
    const invoke = (cmd: string, args: unknown) =>
      page.evaluate(
        ([c, a]) =>
          (
            window as unknown as {
              __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> };
            }
          ).__TAURI_INTERNALS__.invoke(c as string, a),
        [cmd, args] as const,
      );
    const create = async (spec: unknown) =>
      ((await invoke("item_create", { bookId: "the-wake", spec })) as { handle: string }).handle;
    const openExport = async () => {
      await page.getByRole("button", { name: "File" }).click();
      await page.getByRole("menuitem", { name: "Export…" }).click();
    };
    const pane = page.getByTestId("export");
    const notes = pane.getByTestId("export-notes-the-wake");

    const root = await create({ parent: null, itemType: "ROOT", class: "WORLD", name: "Places" });
    const note = await create({
      parent: root,
      itemType: "FILE",
      class: "WORLD",
      layout: "NOTE",
      name: "Harbor Light",
      heading: "H1",
    });
    expect(note).toBeTruthy();
    await openExport();
    await expect(notes).toBeVisible();
    await expect(notes).not.toBeChecked();
    await pane.getByRole("button", { name: "Choose folder…" }).click();
    const run = pane.getByRole("button", { name: "Export", exact: true });
    const sent = async () =>
      ((await page.evaluate("window.__lastInterchangeExport")) as { keys: string[] }).keys;

    await pane.getByRole("checkbox", { name: "Entire universe" }).check();
    await run.click();
    await expect(pane).toContainText("Exported to");
    expect(await sent()).not.toContain("notes:the-wake");

    await notes.check();
    await run.click();
    await expect.poll(sent).toContain("notes:the-wake");
    expect(await sent()).toContain("book:the-wake");

    // Typesetting formats hold manuscript only.
    await pane.getByRole("radio", { name: /Word for typesetting/ }).check();
    await expect(notes).toHaveCount(0);
    await pane.getByRole("checkbox", { name: "The Wake" }).check();
    await run.click();
    await expect.poll(sent).not.toContain("notes:the-wake");
  });

  test("File → Export hides the notes choice when a book has only plan notes", async ({ page }) => {
    await page.evaluate(async () => {
      const { invoke } = (
        window as unknown as {
          __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> };
        }
      ).__TAURI_INTERNALS__;
      const bookId = "the-wake";
      await invoke("item_create", {
        bookId,
        spec: { parent: null, itemType: "FILE", class: "PLOT", layout: "NOTE", name: "Premise" },
      });
      const items = (await invoke("book_tree", { bookId })) as { handle: string; layout?: string }[];
      const info = (await invoke("work_get", { bookId })) as { work: Record<string, unknown> };
      const nodes = Object.fromEntries(
        items.filter((i) => i.layout === "NOTE").map((i) => [i.handle, { role: "plan" }]),
      );
      await invoke("work_set", { bookId, work: { ...info.work, nodes } });
    });
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Export…" }).click();
    const pane = page.getByTestId("export");
    await expect(pane.getByRole("checkbox", { name: "The Wake" })).toBeVisible();
    await expect(pane.getByTestId("export-notes-the-wake")).toHaveCount(0);
  });

  test("File → Export writes a reading-copy EPUB with the language the writer typed", async ({ page }) => {
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Export…" }).click();
    const pane = page.getByTestId("export");
    await pane.getByRole("radio", { name: "EPUB (reading copy)" }).check();
    const options = pane.getByTestId("epub-options");
    await expect(options.getByRole("radio", { name: "The Wake" })).toBeChecked();
    const language = pane.getByTestId("export-epub-language");
    await expect(language).toHaveValue("en");
    await expect(pane.getByLabel("ISBN")).toHaveCount(0);
    await expect(pane.getByLabel("Copyright year")).toHaveCount(0);
    await expect(pane.getByRole("checkbox", { name: "Entire universe" })).toHaveCount(0);
    await expect(pane).toContainText("no ISBN, and no cover");
    await expect(pane.getByRole("button", { name: "Export", exact: true })).toBeDisabled();
    await language.fill("en-GB");
    await pane.getByRole("button", { name: "Choose folder…" }).click();
    await pane.getByRole("button", { name: "Export", exact: true }).click();
    await expect(pane).toContainText("the-wake.epub");
    await expect(pane).not.toContainText(".pdf");
    const last = await page.evaluate("window.__lastEpubExport");
    expect(last).toEqual({ bookId: "the-wake", dest: "/tmp/ember-export", language: "en-GB" });
  });

  test("Import preview says what it will leave out and still imports", async ({
    page,
  }, testInfo) => {
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Import…" }).click();
    const pane = page.getByTestId("import");
    const line = pane.getByTestId("import-left-out");
    const source = pane.getByRole("button", { name: "Choose source…" });

    await source.click();
    await expect(pane.getByTestId("import-preview")).toContainText("Harbor");
    await expect(line).toHaveCount(0);

    await pane.getByRole("radio", { name: "OpenDocument (ODT)" }).click();
    await source.click();
    await expect(line).toHaveText("Not imported: 1 comment. The original file is not changed.");

    await pane.getByRole("radio", { name: "Word (DOCX)" }).click();
    await source.click();
    await expect(line).toHaveText(
      "Not imported: 3 comments, 1 picture, 2 tracked deletions. The original file is not changed.",
    );
    await expect(line).toHaveAttribute("role", "status");
    await expect(pane.getByRole("button", { name: "Import", exact: true })).toBeEnabled();
    await line.scrollIntoViewIfNeeded();
    await page.screenshot({ path: testInfo.outputPath("import-left-out.png") });
  });

  test("Import takes the chosen file's title and error, and keeps a typed title", async ({
    page,
  }) => {
    await page.evaluate(() => {
      Object.assign(window, {
        __aaImportPreviews: {
          "/tmp/a.md": { title: "Alpha" },
          "/tmp/b.md": { title: "Beta" },
          "/tmp/untitled.md": {},
          "/tmp/bad.md": { error: "Cannot read bad.md" },
          "/tmp/slow.md": { title: "Slow", delay: 600 },
          "/tmp/slow-bad.md": { error: "Cannot read slow-bad.md", delay: 600 },
        },
      });
    });
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Import…" }).click();
    const pane = page.getByTestId("import");
    const title = pane.getByLabel("Title");
    const preview = pane.getByTestId("import-preview");
    const choose = async (path: string) => {
      await page.evaluate((pick) => Object.assign(window, { __aaImportPick: pick }), path);
      await pane.getByRole("button", { name: "Choose source…" }).click();
      await expect(pane.getByLabel("Source")).toHaveValue(path);
    };

    await choose("/tmp/a.md");
    await expect(title).toHaveValue("Alpha");
    await choose("/tmp/b.md");
    await expect(title).toHaveValue("Beta");
    await choose("/tmp/untitled.md");
    await expect(preview).toBeVisible();
    await expect(title).toHaveValue("");

    await choose("/tmp/bad.md");
    await expect(pane.getByRole("alert")).toHaveText("Cannot read bad.md");
    await choose("/tmp/a.md");
    await expect(title).toHaveValue("Alpha");
    await expect(pane.getByRole("alert")).toHaveCount(0);

    // A slower first answer arrives last, as a success and as a failure.
    for (const slow of ["/tmp/slow.md", "/tmp/slow-bad.md"]) {
      await choose(slow);
      await choose("/tmp/b.md");
      await expect(title).toHaveValue("Beta");
      await page.waitForTimeout(900);
      await expect(title).toHaveValue("Beta");
      await expect(preview).toContainText("Beta");
      await expect(pane.getByRole("alert")).toHaveCount(0);
    }

    // A format change drops the suggestion with the source.
    await pane.getByRole("radio", { name: "Plain text" }).click();
    await expect(title).toHaveValue("");

    // A typed title stays, even one that reads like the last suggestion.
    await choose("/tmp/a.md");
    await expect(title).toHaveValue("Alpha");
    await title.fill("Mine");
    await title.fill("Alpha");
    await choose("/tmp/b.md");
    await expect(preview).toContainText("Beta");
    await expect(title).toHaveValue("Alpha");
    await pane.getByRole("radio", { name: "Markdown", exact: true }).click();
    await expect(title).toHaveValue("Alpha");
  });

  test("File → Import opens a window to place a document as book, chapter, or scene", async ({
    page,
  }) => {
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Import…" }).click();

    const pane = page.getByTestId("import");
    await expect(pane).toBeVisible();
    await expect(pane.getByRole("heading", { name: "Import" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "Markdown", exact: true })).toBeChecked();
    await expect(pane.getByRole("group", { name: "Format" })).toHaveText(
      /Markdown\s+Plain text\s+OpenDocument \(ODT\)\s+Word \(DOCX\)/,
    );
    await expect(pane.getByRole("radio", { name: "OpenDocument (ODT)" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "Word (DOCX)" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "New book (split chapters)" })).toBeChecked();
    await expect(pane.getByRole("radio", { name: "One chapter" })).toBeVisible();
    await expect(pane.getByRole("radio", { name: "One scene" })).toBeVisible();
    await expect(pane.getByLabel("Source")).toHaveValue("");
    await expect(pane.getByRole("button", { name: "Import", exact: true })).toBeDisabled();

    await pane.getByRole("button", { name: "Choose source…" }).click();
    await expect(pane.getByLabel("Source")).toHaveValue("/tmp/wake.md");
    await expect(pane.getByTestId("import-preview")).toContainText("Harbor");
    await pane.getByRole("button", { name: "Import", exact: true }).click();
    await expect(pane).toContainText("Imported");

    const last = await page.evaluate("window.__lastInterchangeImport");
    expect(last).toEqual({
      format: "md",
      src: "/tmp/wake.md",
      spec: {
        place: "book",
        bookId: null,
        parent: null,
        title: "The Wake",
        splitScenes: false,
        compType: null,
      },
    });
    await expect(page.getByTestId("books-outline")).toBeVisible();
  });

  test("Export is reachable from Compendium without closing the workspace", async ({ page }) => {
    await switchWorkspace(page, "Compendium");
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "Export…" }).click();

    const pane = page.getByTestId("export");
    await expect(pane).toBeVisible();
    await expect(pane.getByRole("checkbox", { name: "test", exact: true })).toBeVisible();
    await pane.getByRole("button", { name: "Close" }).click();
    await expect(pane).toHaveCount(0);
    await expect(page.getByTestId("compendium-outline")).toBeVisible();
    await expect(page.getByTestId("compendium-outline")).toContainText("Characters");
  });
});
