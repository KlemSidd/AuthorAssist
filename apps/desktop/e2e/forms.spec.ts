import { expect, test } from "./fixtures";
import { type Page } from "@playwright/test";
import { installMockTauri } from "./mock-tauri.js";
import { chooseOption, openUniverse } from "./helpers";

async function setWork(page: Page, form: string, labels: Record<string, [string, boolean]>) {
  await page.evaluate(
    ({ form, labels }) => {
      const levels = Object.fromEntries(
        Object.entries(labels).map(([kind, [label, use]]) => [kind, { label, use }]),
      );
      (window as unknown as { __setWork: (id: string, work: unknown) => void }).__setWork("the-wake", {
        schemaVersion: 1,
        form,
        levels,
        lengthScheme: "sfwa",
        nodes: {},
        members: [],
      });
      (window as unknown as { __emitTauri: (e: string, p: unknown) => void }).__emitTauri(
        "work:changed",
        "the-wake",
      );
    },
    { form, labels },
  );
}

async function outlineMenu(page: Page) {
  await page.getByTestId("book-the-wake").locator(".nav-label").click({ button: "right" });
  return page.getByRole("menu");
}

test.describe("forms", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("a book with no work.json keeps today's outline words", async ({ page }) => {
    const menu = await outlineMenu(page);
    for (const name of ["New title page", "New act", "New chapter", "New scene"]) {
      await expect(menu.getByRole("menuitem", { name, exact: true })).toBeVisible();
    }
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("work-status")).toHaveCount(0);
    await expect(page.getByTestId("book-board").locator(".kind").first()).toHaveText("Act");
  });

  test("a serial shows Season and Episode", async ({ page }) => {
    await setWork(page, "serial", {
      group: ["Season", true],
      title: ["Title page", true],
      unit: ["Episode", true],
      scene: ["Scene", true],
      section: ["Beat", false],
    });
    const board = page.getByTestId("book-board");
    await expect(board.locator(".kind").first()).toHaveText("Season");
    const menu = await outlineMenu(page);
    await expect(menu.getByRole("menuitem", { name: "New Season", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "New Episode", exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("work-status")).toContainText("Serial");
  });

  test("a serial opens the Release panel, which records and never posts", async ({ page }) => {
    await setWork(page, "serial", {
      group: ["Season", true],
      title: ["Title page", true],
      unit: ["Episode", true],
      scene: ["Scene", true],
      section: ["Beat", false],
    });
    const menu = await outlineMenu(page);
    await menu.getByRole("menuitem", { name: "Release…", exact: true }).click();
    const panel = page.getByTestId("release-panel");
    await expect(panel).toBeVisible();
    await expect(panel).toContainText("AuthorAssist records release state. It does not post anywhere.");
    const order = panel.getByTestId("reading-order");
    await expect(order).toContainText("The Wake");
    await order.getByRole("radio", { name: "Publication order" }).check();
    await expect(order.getByRole("radio", { name: "Publication order" })).toBeChecked();
  });

  test("a short story offers only Scene", async ({ page }) => {
    await setWork(page, "short-story", {
      group: ["Part", false],
      title: ["Title page", true],
      unit: ["Chapter", false],
      scene: ["Scene", true],
      section: ["Section", false],
    });
    await expect(page.getByTestId("work-status")).toContainText("Short story");
    const menu = await outlineMenu(page);
    await expect(menu.getByRole("menuitem", { name: "New scene", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "New title page", exact: true })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: "New chapter", exact: true })).toHaveCount(0);
    await expect(menu.getByRole("menuitem", { name: "New Part", exact: true })).toHaveCount(0);
  });

  test("New work asks for a form and shows its length band", async ({ page }) => {
    await page.getByRole("button", { name: "File" }).click();
    await page.getByRole("menuitem", { name: "New work…", exact: true }).click();
    const dialog = page.getByTestId("new-work-dialog");
    await expect(dialog).toBeVisible();
    await chooseOption(dialog.getByTestId("new-work-form"), "flash");
    await expect(dialog.getByTestId("new-work-note")).toContainText("Under 1,000 words");
    await dialog.getByTestId("new-work-title").fill("Ash");
    await dialog.getByRole("button", { name: "Create" }).click();
    await expect(dialog).toHaveCount(0);
    const preset = await page.evaluate(() => (window as unknown as { __lastPreset: string }).__lastPreset);
    expect(preset).toBe("flash");
  });
});

test.describe("export by form", () => {
  test("Export offers HTML and a standard manuscript with app-data contact details", async ({ page }) => {
    await page.addInitScript(installMockTauri);
    await page.goto("/?aaWindow=export");
    await expect(page.getByRole("heading", { name: "Export", exact: true })).toBeVisible();
    await expect(page.getByRole("radio", { name: "HTML" })).toBeVisible();
    await page.getByTestId("export-manuscript").check();
    const options = page.getByTestId("manuscript-options");
    await expect(options).toBeVisible();
    await expect(page.getByText("Never written into the universe or a remote.")).toBeVisible();
    await page.getByLabel("Legal name").fill("Quill Tester");
    await page.locator("#export-folder").fill("/tmp/out");
    await page.getByRole("button", { name: "Export", exact: true }).click();
    await expect(page.getByRole("status")).toContainText("/tmp/out/manuscript.docx");
    const spec = await page.evaluate(
      () => (window as unknown as { __lastManuscript: { bookId: string; format: string } }).__lastManuscript,
    );
    expect(spec.bookId).toBe("the-wake");
    expect(spec.format).toBe("docx");
  });
});

test("Installments export one file per episode for a serial", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.addInitScript(() => {
    (window as unknown as { __setWork: (id: string, work: unknown) => void }).__setWork("the-wake", {
      schemaVersion: 1,
      form: "serial",
      levels: {
        group: { label: "Season", use: true },
        title: { label: "Title page", use: true },
        unit: { label: "Episode", use: true, numbered: true },
        scene: { label: "Scene", use: true },
        section: { label: "Beat", use: false },
      },
      lengthScheme: "sfwa",
      nodes: {},
      members: [],
    });
  });
  await page.goto("/?aaWindow=export");
  await page.getByTestId("export-installments").check();
  const options = page.getByTestId("installment-options");
  await expect(options).toContainText("The Wake");
  await expect(page.getByText("Everything since the last export (after 0)")).toBeVisible();
  await page.locator("#export-folder").fill("/tmp/out");
  await page.getByRole("button", { name: "Export", exact: true }).click();
  await expect(page.getByRole("status")).toContainText("001-episode.html");
  const spec = await page.evaluate(
    () =>
      (window as unknown as { __lastInstallment: { select: { kind: string; after: number }; format: string } })
        .__lastInstallment,
  );
  expect(spec.select).toEqual({ kind: "since", after: 0 });
  expect(spec.format).toBe("html");
});
