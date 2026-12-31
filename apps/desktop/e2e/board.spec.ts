import { expect, test } from "./fixtures";
import { type Locator } from "@playwright/test";
import { editorContent, openUniverse } from "./helpers";

function borderWidth(locator: Locator) {
  return locator.evaluate((el) => getComputedStyle(el).borderTopWidth);
}

test.describe("book board", () => {
  test.beforeEach(async ({ page }) => {
    await openUniverse(page);
  });

  test("stacks act bands, wraps chapters, and collapses one act", async ({ page }) => {
    const board = page.getByTestId("book-board");
    await expect(board).toBeVisible();
    const titleBand = board.locator('[data-band-kind="title"]');
    await expect(titleBand.getByRole("button", { name: /Title Page/ })).toBeVisible();
    await expect(titleBand).not.toContainText("Chapter 1");
    await expect(titleBand).not.toContainText("Harbor night");
    await expect(board.getByRole("button", { name: /Harbor night/ })).toContainText(
      "Tide against the pilings",
    );
    await expect(board.getByTestId("board-card-eeeeeeeeeeeee").locator(".desc")).toHaveCount(0);
    await expect(board.getByTestId("board-card-ccccccccccccc").locator(".desc")).toHaveText(
      "Tide against the pilings",
    );
    await expect(board.locator(".kind")).toHaveCount(2);
    await expect(board.locator(".kind").first()).toHaveText("Act");
    const addScene = board.getByRole("button", { name: "New scene" }).first();
    await expect(addScene).toBeVisible();
    await expect(addScene).not.toHaveClass(/primary/);
    await expect(board.getByRole("button", { name: "New chapter" })).toHaveCount(0);
    const night = board.getByTestId("board-card-ccccccccccccc");
    const pilings = board.getByTestId("board-card-5555555555555");
    const nightBox = await night.boundingBox();
    const pilingsBox = await pilings.boundingBox();
    expect(nightBox).not.toBeNull();
    expect(pilingsBox).not.toBeNull();
    expect(pilingsBox!.y).toBeGreaterThan(nightBox!.y + nightBox!.height - 2);
    expect(Math.abs(pilingsBox!.x - nightBox!.x)).toBeLessThan(12);
    const chapterBox = await board.getByTestId("board-chapter-bbbbbbbbbbbbb").boundingBox();
    expect(chapterBox).not.toBeNull();
    expect(nightBox!.x).toBeGreaterThanOrEqual(chapterBox!.x - 1);
    expect(nightBox!.y).toBeGreaterThan(chapterBox!.y);
    expect(nightBox!.x + nightBox!.width).toBeLessThanOrEqual(chapterBox!.x + chapterBox!.width + 1);
    expect(pilingsBox!.x + pilingsBox!.width).toBeLessThanOrEqual(chapterBox!.x + chapterBox!.width + 1);
    expect(pilingsBox!.y + pilingsBox!.height).toBeLessThanOrEqual(chapterBox!.y + chapterBox!.height + 1);
    await expect(board.getByRole("button", { name: /Lanterns/ })).toBeVisible();
    await expect(board.getByRole("button", { name: /Low tide/ })).toBeVisible();

    const actOne = board.locator('[data-band-name="Act One"]');
    const actTwo = board.locator('[data-band-name="Act Two"]');
    await expect(board.locator('[data-band-kind="act"]')).toHaveCount(2);
    const first = await actOne.boundingBox();
    const second = await actTwo.boundingBox();
    const host = await board.boundingBox();
    expect(first).not.toBeNull();
    expect(second).not.toBeNull();
    expect(host).not.toBeNull();
    expect(second!.y).toBeGreaterThan(first!.y + first!.height - 2);
    expect(first!.width).toBeGreaterThan(host!.width * 0.9);
    expect(await borderWidth(actOne)).toBe("0px");
    expect(await borderWidth(board.getByTestId("board-chapter-bbbbbbbbbbbbb"))).toBe("0px");
    expect(await borderWidth(board.getByTestId("board-card-ccccccccccccc"))).toBe("0px");

    const quayWidth = await actOne.getByTestId("board-chapter-eeeeeeeeeeeee").boundingBox();
    const marketWidth = await actOne.getByTestId("board-chapter-fffffffffffff").boundingBox();
    const gateWidth = await actTwo.getByTestId("board-chapter-3333333333333").boundingBox();
    const rootChapter = await board.getByTestId("board-chapter-bbbbbbbbbbbbb").boundingBox();
    expect(quayWidth).not.toBeNull();
    expect(marketWidth).not.toBeNull();
    expect(gateWidth).not.toBeNull();
    expect(rootChapter).not.toBeNull();
    expect(Math.abs(quayWidth!.width - marketWidth!.width)).toBeLessThan(2);
    expect(Math.abs(quayWidth!.width - gateWidth!.width)).toBeLessThan(2);
    expect(Math.abs(quayWidth!.width - rootChapter!.width)).toBeLessThan(2);
    const lanternsBox = await board.getByTestId("board-card-1111111111111").boundingBox();
    const tideBox = await board.getByTestId("board-card-4444444444444").boundingBox();
    const nightCard = await board.getByTestId("board-card-ccccccccccccc").boundingBox();
    expect(lanternsBox).not.toBeNull();
    expect(tideBox).not.toBeNull();
    expect(nightCard).not.toBeNull();
    expect(Math.abs(lanternsBox!.width - tideBox!.width)).toBeLessThan(2);
    expect(Math.abs(lanternsBox!.width - nightCard!.width)).toBeLessThan(2);

    await page.setViewportSize({ width: 520, height: 640 });
    const quay = actOne.getByTestId("board-chapter-eeeeeeeeeeeee");
    const market = actOne.getByTestId("board-chapter-fffffffffffff");
    const quayBox = await quay.boundingBox();
    const marketBox = await market.boundingBox();
    expect(quayBox).not.toBeNull();
    expect(marketBox).not.toBeNull();
    expect(marketBox!.y).toBeGreaterThan(quayBox!.y + quayBox!.height - 2);
    const row = await actOne.getByTestId("board-chapters").evaluate((el) => ({
      scrollWidth: el.scrollWidth,
      clientWidth: el.clientWidth,
    }));
    expect(row.scrollWidth).toBeLessThanOrEqual(row.clientWidth + 1);
    const scroll = await board.evaluate((el) => {
      const style = getComputedStyle(el);
      return {
        overflowX: style.overflowX,
        overflowY: style.overflowY,
        scrollWidth: el.scrollWidth,
        clientWidth: el.clientWidth,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
      };
    });
    expect(scroll.overflowX).toBe("hidden");
    expect(scroll.overflowY).toBe("auto");
    expect(scroll.scrollWidth).toBeLessThanOrEqual(scroll.clientWidth + 1);
    expect(scroll.scrollHeight).toBeGreaterThan(scroll.clientHeight);

    await actTwo.getByRole("button", { name: /Act Two/ }).click();
    await expect(board.getByRole("button", { name: /Low tide/ })).toHaveCount(0);
    await expect(board.getByRole("button", { name: /Lanterns/ })).toBeVisible();
    await expect(actTwo).toContainText("Act Two");
  });

  test("drags a scene onto another chapter through item_move", async ({ page }) => {
    const board = page.getByTestId("book-board");
    await board
      .getByTestId("board-card-ccccccccccccc")
      .dragTo(board.getByTestId("board-card-eeeeeeeeeeeee"));
    await expect.poll(() => page.evaluate("window.__lastItemMove")).toEqual({
        bookId: "the-wake",
        handle: "ccccccccccccc",
        newParent: "eeeeeeeeeeeee",
        newOrder: 0,
      });
    await expect(board.getByTestId("board-chapter-eeeeeeeeeeeee")).toContainText("Harbor night");
    await expect(board.getByTestId("board-chapter-bbbbbbbbbbbbb")).not.toContainText("Harbor night");
  });

  test("opening a card and returning keeps the unsaved editor text", async ({ page }) => {
    const board = page.getByTestId("book-board");
    await board.getByRole("button", { name: /Harbor night/ }).click();
    await expect(page.getByTestId("editor")).toBeVisible();
    await expect(page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ })).toBeVisible();
    await editorContent(page).click();
    await page.keyboard.type(" Salt on the wind.");
    await expect(editorContent(page)).toContainText("Salt on the wind");

    await page.getByTestId("back-to-board").click();
    await expect(board).toBeVisible();
    await expect(page.getByTestId("editor")).toBeHidden();

    await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
    await expect(editorContent(page)).toContainText("Salt on the wind");
    await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
  });

  test("asks for a scene name and leaves the board when cancelled", async ({ page }) => {
    const board = page.getByTestId("book-board");
    page.once("dialog", (dialog) => {
      expect(dialog.message()).toBe("Scene name");
      void dialog.dismiss();
    });
    await board.getByRole("button", { name: "New scene" }).first().click();
    await expect(board.getByRole("button", { name: /Harbor night/ })).toBeVisible();
  });
});

test.describe("empty book board", () => {
  test("an empty book offers one way to start", async ({ page }) => {
    await page.addInitScript(() => {
      window.__aaBoardOverride = {
        novelRoot: "0000000000001",
        novelName: "Novel",
        title: {
          handle: "aaaaaaaaaaaaa",
          role: "title",
          name: "Title Page",
          description: "",
          rel: "books/the-wake/content/aaaaaaaaaaaaa.nwd",
        },
        bands: [
          {
            act: {
              handle: "aaaaaaaaaaaaa",
              role: "title",
              name: "Title Page",
              description: "",
              rel: "books/the-wake/content/aaaaaaaaaaaaa.nwd",
            },
            chapters: [],
          },
        ],
      };
    });
    await openUniverse(page);
    const board = page.getByTestId("book-board");
    await expect(board.getByText("This book starts with a scene.")).toBeVisible();
    await expect(board.getByRole("button", { name: "Title Page" })).toHaveCount(0);
    const start = board.getByRole("button", { name: "New scene" });
    await expect(start).toHaveClass(/primary/);
    await expect(board.getByRole("button", { name: "New chapter" })).toHaveCount(0);
    page.once("dialog", (dialog) => {
      expect(dialog.message()).toBe("Scene name");
      void dialog.dismiss();
    });
    await start.click();
  });

  test("an empty act says to add a chapter", async ({ page }) => {
    await page.addInitScript(() => {
      window.__aaBoardOverride = {
        novelRoot: "0000000000001",
        novelName: "Novel",
        title: null,
        bands: [
          {
            act: {
              handle: "ddddddddddddd",
              role: "act",
              name: "Act One",
              description: "",
              rel: null,
            },
            chapters: [],
          },
        ],
      };
    });
    await openUniverse(page);
    const board = page.getByTestId("book-board");
    await expect(board.getByText("This act starts with a chapter.")).toBeVisible();
    await expect(board.getByText("This book starts with a scene.")).toHaveCount(0);
    const add = board.getByRole("button", { name: "New chapter" });
    await expect(add).toBeVisible();
    await expect(add).not.toHaveClass(/primary/);
    page.once("dialog", (dialog) => {
      expect(dialog.message()).toBe("Chapter name");
      void dialog.dismiss();
    });
    await add.click();
  });
});
