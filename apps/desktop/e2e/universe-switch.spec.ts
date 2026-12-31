import { expect, test } from "./fixtures";
import { editorContent, openUniverse } from "./helpers";

// An MCP `universe_open` switches the backend; the window follows (#496).

type SwitchWindow = {
  __aaCurrent?: { id: string; name: string };
  __emitTauri: (event: string, payload: unknown) => void;
};

test("the window follows an MCP universe switch", async ({ page }) => {
  await openUniverse(page);
  await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
  await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
  await page.evaluate(() => {
    const w = window as unknown as SwitchWindow;
    w.__aaCurrent = { id: "u2", name: "Salt Archive" };
    w.__emitTauri("universe:switched", { id: "u2" });
  });
  await expect(page.getByText("An MCP connection opened Salt Archive.").first()).toBeVisible();
  // The window itself now names the new universe, not only the notice.
  await expect(page.getByText("Salt Archive", { exact: true }).first()).toBeVisible();
  await expect(page.getByText("Ember Sea", { exact: true })).toHaveCount(0);
  // The old universe's editor is gone, so it cannot save into the new one.
  await expect(page.getByText("The tide pulled at the pilings")).toHaveCount(0);
});

test("a switch event for the open universe is ignored", async ({ page }) => {
  await openUniverse(page);
  await page.getByTestId("books-outline").getByRole("treeitem", { name: /Harbor night/ }).click();
  await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
  await page.evaluate(() => {
    (window as unknown as SwitchWindow).__emitTauri("universe:switched", { id: "u1" });
  });
  await expect(page.getByText(/An MCP connection opened/)).toHaveCount(0);
  await expect(editorContent(page)).toContainText("The tide pulled at the pilings");
});
