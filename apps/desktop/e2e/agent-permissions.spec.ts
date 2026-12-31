import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";
import { chooseOption } from "./helpers";

type Levels = Record<string, string>;
type Store = { application: Levels; universes: Record<string, Levels>; books: Record<string, Levels> };
type Setup = {
  __aaGrants?: { panel?: Partial<Store>; mcp?: Partial<Store> };
  __aaGrantsDamaged?: string[];
  __aaNoUniverse?: boolean;
  __aaRecents?: unknown[];
};

/** Opens the page. `setup` is what the mock finds on `window`. */
async function openPage(page: Page, setup: Setup = {}) {
  await page.addInitScript((values) => Object.assign(window, values), setup);
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=agents");
  await expect(page.getByRole("heading", { name: "Agent permissions", exact: true })).toBeVisible();
  await expect(page.getByTestId("agent-scope")).toBeVisible();
}

/** What is saved for each surface. */
async function saved(page: Page): Promise<{ panel: Store; mcp: Store }> {
  return page.evaluate(async () => {
    const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string) => Promise<unknown> } })
      .__TAURI_INTERNALS__.invoke;
    const view = (await invoke("agent_grants_get")) as Record<"panel" | "mcp", { grants: Store }>;
    return { panel: view.panel.grants, mcp: view.mcp.grants };
  });
}

const EMPTY: Store = { application: {}, universes: {}, books: {} };
const mcp = (page: Page, area: string) => page.getByRole("combobox", { name: `${area}, MCP connections`, exact: true });
const panel = (page: Page, area: string) => page.getByRole("combobox", { name: `${area}, Assistant panel`, exact: true });
const options = (page: Page) => page.getByRole("option").allTextContents();

test("each area offers its own levels and starts at today's defaults", async ({ page }) => {
  await openPage(page);
  await expect(panel(page, "Planning")).toHaveAttribute("data-value", "propose");
  await expect(panel(page, "Compendium")).toHaveAttribute("data-value", "propose");
  await expect(mcp(page, "Planning")).toHaveAttribute("data-value", "read");
  await expect(page.getByTestId("agent-panel-Editing")).toContainText("Read");
  await expect(panel(page, "Manuscript")).toHaveCount(0);
  await expect(page.getByTestId("agent-panel-Remotes")).toContainText("Not available");
  await expect(page.getByTestId("agent-area-Remotes")).toContainText("Restore replaces files on this computer.");
  await expect(page.getByText("You always apply it.")).toBeVisible();

  for (const [area, want] of [
    ["Library", ["Off", "Read", "Propose"]],
    ["Manuscript", ["Off", "Read", "Propose", "Act"]],
    ["Compendium", ["Off", "Read", "Propose", "Act"]],
    ["Sync and backup", ["Off", "Read", "Act"]],
    ["Diagnostics", ["Off", "Read"]],
  ] as const) {
    await mcp(page, area).click();
    expect((await options(page)).map((text) => text.trim())).toEqual([...want]);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("option")).toHaveCount(0);
  }
  await expect(page.getByTestId("agent-area-Compendium")).toContainText("Deletes, pictures, and changes to pages hidden from AI still wait in your Inbox.");
  // Looking changes nothing.
  expect(await saved(page)).toEqual({ panel: EMPTY, mcp: EMPTY });
});

test("Propose and Act are both kept, and one surface leaves the other alone", async ({ page }) => {
  await openPage(page);
  for (const [name, area] of [
    ["Manuscript", "Editing"],
    ["Jobs", "Jobs"],
  ] as const) {
    for (const level of ["act", "propose"]) {
      await chooseOption(mcp(page, name), level);
      await expect(page.getByTestId("agent-status")).toContainText(`${name}, MCP connections`);
      expect((await saved(page)).mcp.application[area]).toBe(level);
      await expect(mcp(page, name)).toHaveAttribute("data-value", level);
    }
  }
  expect((await saved(page)).panel).toEqual(EMPTY);
  await chooseOption(panel(page, "Planning"), "act");
  await expect(page.getByTestId("agent-status")).toContainText("Planning, Assistant panel: Act.");
  expect(await saved(page)).toEqual({
    panel: { ...EMPTY, application: { Planning: "act" } },
    mcp: { ...EMPTY, application: { Editing: "propose", Jobs: "propose" } },
  });
});

test("a work uses the universe's level, then every universe's", async ({ page }) => {
  await openPage(page);
  await chooseOption(mcp(page, "Library"), "off");
  await chooseOption(page.getByTestId("agent-scope"), "universe");
  // The open universe is chosen first.
  await expect(page.getByTestId("agent-universe")).toHaveText(/Ember Sea \(open\)/);
  await expect(mcp(page, "Library")).toHaveText(/Same as every universe \(Off\)/);
  await chooseOption(mcp(page, "Library"), "propose");

  await chooseOption(page.getByTestId("agent-scope"), "work");
  await expect(page.getByTestId("agent-scope-note")).toContainText("Choose a work");
  await expect(mcp(page, "Library")).toHaveCount(0);
  await chooseOption(page.getByTestId("agent-work"), "the-wake");
  await expect(mcp(page, "Library")).toHaveText(/Same as the universe \(Propose\)/);
  await expect(mcp(page, "Metadata")).toHaveText(/Same as every universe \(Read\)/);
  // A job or a sync is not about one work, so there is nothing to choose.
  await expect(page.getByTestId("agent-mcp-Jobs")).toContainText("Set for the whole universe.");
  await expect(mcp(page, "Jobs")).toHaveCount(0);
  await chooseOption(mcp(page, "Library"), "read");
  await chooseOption(panel(page, "Planning"), "off");
  await expect(page.getByTestId("agent-status")).toContainText("Planning");
  expect(await saved(page)).toEqual({
    panel: { ...EMPTY, books: { "u1/the-wake": { Planning: "off" } } },
    mcp: {
      application: { Library: "off" },
      universes: { u1: { Library: "propose" } },
      books: { "u1/the-wake": { Library: "read" } },
    },
  });

  // One area goes back to the settings above, then the whole scope does.
  await chooseOption(mcp(page, "Library"), "inherit");
  await expect(mcp(page, "Library")).toHaveText(/Same as the universe \(Propose\)/);
  await expect(page.getByTestId("agent-clear-mcp")).toBeDisabled();
  await page.getByTestId("agent-clear-panel").click();
  await expect(panel(page, "Planning")).toHaveAttribute("data-value", "inherit");
  expect((await saved(page)).panel).toEqual(EMPTY);

  await page.getByTestId("agent-own").getByRole("button", { name: "Ember Sea (open)" }).click();
  await expect(page.getByTestId("agent-scope")).toHaveAttribute("data-value", "universe");
  await page.getByTestId("agent-clear-mcp").click();
  await expect(mcp(page, "Library")).toHaveText(/Same as every universe \(Off\)/);
  expect((await saved(page)).mcp).toEqual({ ...EMPTY, application: { Library: "off" } });
});

test("a universe that is not open keeps its choice under its own id", async ({ page }) => {
  await openPage(page);
  await chooseOption(page.getByTestId("agent-scope"), "universe");
  await chooseOption(page.getByTestId("agent-universe"), "u2");
  await chooseOption(mcp(page, "Jobs"), "act");
  await expect(page.getByTestId("agent-status")).toContainText("Jobs");
  expect((await saved(page)).mcp).toEqual({ ...EMPTY, universes: { u2: { Jobs: "act" } } });
  await chooseOption(page.getByTestId("agent-universe"), "u1");
  await expect(mcp(page, "Jobs")).toHaveAttribute("data-value", "inherit");
});

test("Set all to Read lowers and never raises", async ({ page }) => {
  await openPage(page, {
    __aaGrants: { mcp: { application: { Library: "off", Jobs: "act", Editing: "propose" }, universes: { u1: { Remotes: "act" } } } },
  });
  await page.getByTestId("agent-read-mcp").click();
  await expect(mcp(page, "Jobs")).toHaveAttribute("data-value", "read");
  await expect(mcp(page, "Manuscript")).toHaveAttribute("data-value", "read");
  await expect(mcp(page, "Library")).toHaveAttribute("data-value", "off");
  await expect(page.getByTestId("agent-read-mcp")).toBeDisabled();
  // The panel has its own button.
  await expect(panel(page, "Planning")).toHaveAttribute("data-value", "propose");
  await expect(page.getByTestId("agent-read-panel")).toBeEnabled();

  // In a universe, an inherited Off is not turned into Read.
  await chooseOption(page.getByTestId("agent-scope"), "universe");
  await page.getByTestId("agent-read-mcp").click();
  await expect(mcp(page, "Sync and backup")).toHaveAttribute("data-value", "read");
  await expect(mcp(page, "Library")).toHaveText(/Same as every universe \(Off\)/);
  expect((await saved(page)).mcp.universes.u1).not.toHaveProperty("Library");
});

test("a damaged file is explained and repaired one area at a time", async ({ page }) => {
  await openPage(page, { __aaGrantsDamaged: ["panel", "mcp"] });
  const problem = page.getByTestId("agent-problem");
  await expect(problem).toContainText("Every permission is Off.");
  await expect(problem).toContainText("Your first choice repairs the file.");
  await expect(problem).toContainText("agent-grants.json");
  await expect(page.getByTestId("agent-read-mcp")).toBeDisabled();
  await expect(page.getByTestId("agent-read-panel")).toBeDisabled();

  // The panel reads either way, and the page says so.
  await expect(problem).toContainText("The Assistant panel can still read your universe");
  await expect(page.getByTestId("agent-panel-Editing")).toHaveText(/Read/);
  await expect(panel(page, "Manuscript")).toHaveCount(0);
  await chooseOption(mcp(page, "Jobs"), "read");
  await expect(problem).toHaveCount(0);
  const now = await saved(page);
  expect(Object.entries(now.mcp.application).filter(([, level]) => level !== "off")).toEqual([["Jobs", "read"]]);
  expect(new Set(Object.values(now.panel.application))).toEqual(new Set(["off"]));

  // The panel still says why it is off.
  await expect(page.getByTestId("agent-panel-Compendium")).toContainText("the permissions file was damaged");
  await expect(page.getByText("Every area is Off. Choose a level below to turn one on.")).toHaveCount(1);
  await chooseOption(panel(page, "Compendium"), "propose");
  await expect(panel(page, "Planning")).toHaveAttribute("data-value", "off");
  await expect(page.getByText("the permissions file was damaged")).toHaveCount(0);
});

test("one damaged surface is named", async ({ page }) => {
  await openPage(page, { __aaGrantsDamaged: ["panel"] });
  await expect(page.getByTestId("agent-problem")).toContainText("Every permission for the Assistant panel is Off.");
  await expect(mcp(page, "Library")).toHaveAttribute("data-value", "read");
});

test("no open universe, no universes, and a universe with no works", async ({ page }) => {
  await openPage(page, { __aaNoUniverse: true });
  await chooseOption(page.getByTestId("agent-scope"), "universe");
  await expect(page.getByTestId("agent-universe")).toHaveAttribute("data-value", "u1");
  await expect(page.getByTestId("agent-universe")).not.toContainText("(open)");
  await chooseOption(page.getByTestId("agent-scope"), "work");
  await chooseOption(page.getByTestId("agent-universe"), "u3");
  await expect(page.getByTestId("agent-scope-note")).toContainText("This universe has no works yet");

  await page.addInitScript(() => Object.assign(window, { __aaRecents: [] }));
  await page.reload();
  await chooseOption(page.getByTestId("agent-scope"), "universe");
  await expect(page.getByTestId("agent-scope-note")).toContainText("There are no universes yet.");
  await expect(page.getByTestId("agent-universe")).toHaveCount(0);
});

test("settings left by a removed universe or work can be seen and cleared", async ({ page }) => {
  await openPage(page, {
    __aaGrants: { mcp: { universes: { gone: { Remotes: "act" } }, books: { "u1/lost": { Editing: "act" } } } },
  });
  await page.getByRole("button", { name: "Universe no longer listed (gone)", exact: true }).click();
  await expect(mcp(page, "Sync and backup")).toHaveAttribute("data-value", "act");
  await page.getByTestId("agent-clear-mcp").click();
  await expect(page.getByTestId("agent-status")).toContainText("every area uses the settings above");
  await page.getByRole("button", { name: /Work no longer listed \(lost\)/ }).click();
  await expect(mcp(page, "Manuscript")).toHaveAttribute("data-value", "act");
  await mcp(page, "Manuscript").click();
  await page.getByRole("option", { name: "Same as every universe (Read)" }).click();
  // Nothing is left to show for it.
  await expect(page.getByTestId("agent-scope")).toHaveAttribute("data-value", "every");
  await expect(page.getByTestId("agent-own")).toHaveCount(0);
  expect((await saved(page)).mcp).toEqual(EMPTY);
});

test("a save that fails shows the saved level and can be tried again", async ({ page }) => {
  await openPage(page);
  const failing = (on: boolean) => page.evaluate((value) => Object.assign(window, { __aaGrantsFail: value }), on);
  await failing(true);
  await mcp(page, "Jobs").click();
  await page.getByRole("option", { name: "Act" }).click();
  await expect(page.getByRole("alert")).toContainText("could not be saved");
  await expect(mcp(page, "Jobs")).toHaveAttribute("data-value", "read");
  await failing(false);
  await chooseOption(mcp(page, "Jobs"), "act");
  expect((await saved(page)).mcp.application).toEqual({ Jobs: "act" });
});

test("the keyboard sets a level and keeps its place", async ({ page }) => {
  await openPage(page);
  const jobs = mcp(page, "Jobs");
  await expect(jobs).toHaveAccessibleDescription(/start and stop jobs/);
  await jobs.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("option", { name: "Propose" })).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(jobs).toHaveAttribute("data-value", "propose");
  await expect(jobs).toBeFocused();
  await expect(page.getByRole("status")).toContainText("Jobs, MCP connections: Propose.");
  const read = page.getByRole("button", { name: "Set all to Read, MCP connections" });
  await read.focus();
  await page.keyboard.press("Enter");
  await expect(jobs).toHaveAttribute("data-value", "read");
  await expect(read).toBeFocused();
});

test("the MCP column stays when the server is off, and the fixed rows link out", async ({ page }) => {
  await openPage(page);
  await expect(page.getByTestId("agent-mcp-off")).toContainText("The MCP server is off");
  await expect(mcp(page, "Library")).toBeEnabled();
  await page.getByTestId("agent-permissions").getByRole("button", { name: "Outside tools" }).click();
  await expect(page.getByRole("heading", { name: "Outside tools", exact: true })).toBeVisible();
});

test("Writing methods lists your saved version and Reset asks first", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=methods");
  await expect(page.getByRole("heading", { name: "Writing methods", exact: true })).toBeVisible();
  await expect(page.getByTestId("writing-method-snowflake")).toContainText("As shipped");
  await page.evaluate(async () => {
    const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } })
      .__TAURI_INTERNALS__.invoke;
    const cur = (await invoke("universe_current")) as { universe: { books: { id: string }[] } };
    const bookId = cur.universe.books[0]!.id;
    await invoke("plan_start", { spec: { bookId, steps: null, compendiumIds: [], fromOutline: false } });
    await invoke("plan_rename_step", { bookId, step: "sentence", label: "Logline" });
    await invoke("plan_pack_save_default", { bookId });
  });
  // Leave the pane and come back: it reads the saved versions again.
  await page.getByRole("button", { name: "Agent permissions" }).click();
  await page.getByRole("button", { name: "Writing methods" }).click();
  await expect(page.getByTestId("writing-method-snowflake")).toContainText("Your version, saved");
  await expect(page.getByTestId("writing-method-snowflake")).toContainText("1 renamed step");
  await page.getByTestId("writing-method-reset-snowflake").click();
  const confirm = page.getByTestId("writing-method-reset-confirm");
  await expect(confirm).toContainText("Plans you already started, and all of their notes, stay exactly as they are.");
  // Cancel is the default.
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByTestId("writing-method-snowflake")).toContainText("Your version, saved");
  await page.getByTestId("writing-method-reset-snowflake").click();
  await page.getByTestId("writing-method-reset-yes").click();
  await expect(page.getByTestId("writing-method-snowflake")).toContainText("As shipped");
});
