import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";
import { installMockTauri } from "./mock-tauri.js";

test("a bookcase shows the universe, its books, and the date", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  const heading = await page.getByRole("heading", { name: "Library" }).boundingBox();
  expect(heading?.y ?? 999).toBeLessThan(80);

  const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" }).locator(".case");
  const lantern = page.getByRole("listitem").filter({ hasText: "Lantern Market" }).locator(".case");
  await expect(ember).toBeVisible();
  await expect(lantern).toBeVisible();
  await expect(page.getByRole("button", { name: /Glass River/ })).toBeVisible();
  await expect(page.getByRole("button", { name: /Ember Sea/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Lantern Market/ })).toHaveCount(0);
  await expect(ember.getByRole("button", { name: "The Wake" })).toBeVisible();
  await expect(page.getByRole("button", { name: "New universe" })).not.toHaveClass(/primary/);

  const emberBox = await ember.boundingBox();
  const lanternBox = await lantern.boundingBox();
  expect(emberBox).not.toBeNull();
  expect(lanternBox).not.toBeNull();
  expect(lanternBox!.x).toBeGreaterThan(emberBox!.x + 40);
  expect(Math.abs(lanternBox!.y - emberBox!.y)).toBeLessThan(24);

  await expect(ember.locator(".cover")).toHaveCount(5);
  await expect(ember).toContainText("The Wake");
  const glass = page.getByRole("listitem").filter({ hasText: "Glass River" });
  await expect(glass.locator(".board")).toBeVisible();
  await expect(glass.locator(".cover")).toHaveCount(0);

  await expect(page.locator("body")).not.toContainText("u1");
  await expect(page.locator("body")).not.toContainText("u2");
  await expect(page.locator("body")).not.toContainText("the-wake");
  await expect(page.locator("body")).not.toContainText("/tmp/");
  await expect(page.locator("body")).not.toContainText("2026-09-10T");
  await expect(page.locator("body")).toContainText("2026");
});

test("a universe draws one shelf per series, including an empty shelf", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaRecents = [
      {
        name: "Ember Sea",
        id: "u1",
        openedAt: "2026-09-10T00:00:00Z",
        shelves: [
          {
            name: "Harbor",
            books: [
              { id: "the-wake", title: "The Wake" },
              { id: "harbor-glass", title: "Harbor Glass" },
            ],
          },
          { name: "Winter", books: [] },
          {
            name: "Inland",
            books: [{ id: "night-pilings", title: "Night Pilings" }],
          },
        ],
      },
    ];
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/");

  const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" }).locator(".case");
  await expect(ember).toBeVisible();
  await expect(ember.locator(".shelf")).toHaveCount(3);
  await expect(ember.getByText("Harbor", { exact: true })).toBeVisible();
  await expect(ember.getByText("Winter", { exact: true })).toBeVisible();
  await expect(ember.getByText("Inland", { exact: true })).toBeVisible();
  await expect(ember.locator(".cover")).toHaveCount(3);
  await expect(ember).toContainText("The Wake");
  await expect(ember).toContainText("Night Pilings");

  const winter = ember.locator(".shelf").filter({ hasText: "Winter" });
  await expect(winter.locator(".board")).toBeVisible();
  await expect(winter.locator(".cover")).toHaveCount(0);
  const harborBox = await ember.locator(".shelf").filter({ hasText: "Harbor" }).boundingBox();
  const inlandBox = await ember.locator(".shelf").filter({ hasText: "Inland" }).boundingBox();
  expect(harborBox).not.toBeNull();
  expect(inlandBox).not.toBeNull();
  expect(inlandBox!.y).toBeGreaterThan(harborBox!.y + 20);

  await expect(page.getByRole("button", { name: "Harbor", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Winter", exact: true })).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("the-wake");
  await expect(page.locator("body")).not.toContainText("u1");
  await expect(page.locator("body")).not.toContainText("s-harbor");

  await winter.getByText("Winter", { exact: true }).click();
  await ember.getByText("Ember Sea", { exact: true }).click();
  await expect(page.getByTestId("books-outline")).toHaveCount(0);

  await ember.getByRole("button", { name: "The Wake" }).click();
  const outline = page.getByTestId("books-outline");
  await expect(outline).toBeVisible();
  await expect(page.getByRole("banner").getByText("Ember Sea")).toBeVisible();
  await expect(outline.getByText("The Wake")).toBeVisible();
  await expect(outline.getByRole("treeitem", { name: "Novel" })).toBeVisible();
  await expect(page.getByTestId("book-the-wake")).toBeVisible();
  await expect(page.getByTestId("book-harbor-glass")).toHaveCount(0);
  await expect(page.getByTestId("book-night-pilings")).toHaveCount(0);
  await expect(page.getByTestId("other-books")).toHaveCount(0);
});

test("a cover opens that book, and another title replaces it", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaExtraBooks = [
      {
        id: "harbor-glass",
        slug: "harbor-glass",
        title: "Harbor Glass",
        order: 2,
        path: "books/harbor-glass",
      },
    ];
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/");

  const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
  await ember.getByText("Ember Sea", { exact: true }).click();
  await expect(page.getByTestId("books-outline")).toHaveCount(0);

  await ember.getByRole("button", { name: "Harbor Glass" }).click();
  const outline = page.getByTestId("books-outline");
  await expect(page.getByTestId("book-harbor-glass")).toContainText("Harbor Glass chapter");
  await expect(outline.getByText("Harbor night")).toHaveCount(0);
  await expect(page.getByTestId("book-the-wake")).toHaveCount(0);
  await expect(page.getByTestId("holdings")).toBeVisible();

  await page.getByTestId("other-books").getByRole("button", { name: "The Wake" }).click();
  await expect(page.getByTestId("book-the-wake")).toContainText("Harbor night");
  await expect(page.getByTestId("book-harbor-glass")).toHaveCount(0);
  await expect(outline.getByText("Harbor Glass chapter")).toHaveCount(0);
  await expect(page.getByTestId("other-books").getByRole("button", { name: "Harbor Glass" })).toBeVisible();
  await expect(page.getByTestId("holdings")).toBeVisible();
});

test("the library is a visit back to the open book", async ({ page }) => {
  await openUniverse(page);
  await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
  const editor = editorContent(page);
  await editor.click();
  await page.keyboard.type(" Still here.");
  await expect(editor).toContainText("Still here.");

  await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Back to The Wake" })).toBeVisible();
  await expect(page.getByRole("tablist", { name: "Workspace" })).toBeVisible();

  await page.getByRole("button", { name: "Back to The Wake" }).click();
  await expect(page.getByRole("heading", { name: "Library" })).toHaveCount(0);
  await expect(editor).toContainText("Still here.");
  await expect(page.getByTestId("books-outline")).toContainText("Harbor night");
  await expect(page.getByTestId("book-the-wake")).toBeVisible();

  await page.locator(".menubar").getByRole("button", { name: "File", exact: true }).click();
  await expect(page.getByRole("button", { name: "Switch universe…" })).toHaveCount(0);
  await expect(page.getByRole("menuitem", { name: "Library", exact: true })).toBeVisible();
});

test("the library can replace the open book without leaving the universe", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaExtraBooks = [
      {
        id: "harbor-glass",
        slug: "harbor-glass",
        title: "Harbor Glass",
        order: 2,
        path: "books/harbor-glass",
      },
    ];
  });
  await openUniverse(page);
  await page.locator(".menubar").getByRole("button", { name: "Library", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Library" })).toBeVisible();

  const ember = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
  await ember.getByRole("button", { name: "Harbor Glass" }).click();
  await expect(page.getByRole("heading", { name: "Library" })).toHaveCount(0);
  await expect(page.getByTestId("book-harbor-glass")).toContainText("Harbor Glass chapter");
  await expect(page.getByTestId("book-the-wake")).toHaveCount(0);
  await expect(page.getByRole("tablist", { name: "Workspace" })).toBeVisible();
});

test("an empty library is one sentence and one action", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaRecents = [];
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  await expect(page.getByText("A new universe stays on this computer.")).toBeVisible();
  const start = page.getByRole("button", { name: "New universe" });
  await expect(start).toHaveClass(/primary/);
  const startBox = await start.boundingBox();
  expect(startBox).not.toBeNull();
  expect(startBox!.y).toBeLessThan(320);
  expect(startBox!.x).toBeLessThan(160);

  await start.click();
  await expect(page.getByRole("button", { name: "New universe" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Create" })).toHaveClass(/primary/);
  await page.getByLabel("Name").fill("Northwater");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByTestId("books-outline")).toBeVisible();
});

test("a locked universe keeps one status and one next step on its row", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaLockOpen = true;
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  const row = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
  await row.getByRole("button", { name: "The Wake" }).click();
  await expect(row.getByText("Open on another computer.")).toBeVisible();
  await expect(row.getByRole("button", { name: "Clear lock and open" })).toBeVisible();
  await expect(page.locator("body")).not.toContainText("universe.lock");
  await expect(page.getByRole("listitem").filter({ hasText: "Lantern Market" })).toBeVisible();
});

test("the universe being opened shows a calm status", async ({ page }) => {
  await page.addInitScript(() => {
    window.__aaHangOpen = true;
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/");
  const row = page.getByRole("listitem").filter({ hasText: "Ember Sea" });
  await row.getByRole("button", { name: "The Wake" }).click();
  await expect(row.getByText("Opening…")).toBeVisible();
  await expect(page.getByRole("listitem").filter({ hasText: "Lantern Market" })).toBeVisible();
});
