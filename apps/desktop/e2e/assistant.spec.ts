import { expect, test } from "./fixtures";
import { type Page } from "@playwright/test";
import { chooseOption, editorContent, openContext, openUniverse, switchWorkspace } from "./helpers";

// The Assistant panel (design § Assistant panel, epic #403).

function panel(page: Page) {
  return page.getByTestId("assistant-panel");
}

async function openPanel(page: Page) {
  await panel(page).getByRole("button", { name: "Show assistant" }).first().click();
  await expect(panel(page)).toHaveAttribute("data-open", "true");
}

async function openScene(page: Page, name: string) {
  await page.getByTestId("books-outline").getByRole("treeitem", { name, exact: true }).locator("> .row-label .name").click();
}

/** Back to the open book after a reload (the init script stays installed). */
async function reopen(page: Page) {
  await page.reload();
  await page.getByRole("listitem").filter({ hasText: "Ember Sea" }).getByRole("button", { name: "The Wake" }).click();
  await expect(page.getByRole("tablist", { name: "Workspace" })).toBeVisible();
}

test.describe("Assistant panel", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      (window as unknown as { __aaProviders?: unknown }).__aaProviders = [
        { provider: "xai", modelId: "grok-4.7", hasKey: true, isDefault: true, recentModels: [], modelWindows: {}, mcpAvailable: true },
        { provider: "anthropic", modelId: "claude-sonnet-5-5", hasKey: true, isDefault: false, recentModels: ["claude-haiku-5-5"], modelWindows: {}, mcpAvailable: true },
      ];
    });
    await openUniverse(page);
  });

  test("docks collapsed, opens, resizes, and keeps its layout after a reload", async ({ page }) => {
    await expect(panel(page)).toHaveAttribute("data-open", "false");
    await expect(page.getByTestId("assistant-rail")).toBeVisible();
    await openPanel(page);
    const before = (await panel(page).boundingBox())!.width;
    expect(before).toBeGreaterThanOrEqual(320);

    const handle = page.getByTestId("assistant-resize");
    await handle.focus();
    for (let i = 0; i < 4; i += 1) {
      await page.keyboard.press("ArrowLeft");
    }
    const wider = (await panel(page).boundingBox())!.width;
    expect(wider).toBeGreaterThan(before + 40);
    // Never more than half the window.
    for (let i = 0; i < 60; i += 1) {
      await page.keyboard.press("Shift+ArrowLeft");
    }
    expect((await panel(page).boundingBox())!.width).toBeLessThanOrEqual(1280 / 2 + 1);
    const saved = (await panel(page).boundingBox())!.width;

    await reopen(page);
    await expect(panel(page)).toHaveAttribute("data-open", "true");
    expect(Math.abs((await panel(page).boundingBox())!.width - saved)).toBeLessThan(2);

    await panel(page).getByRole("button", { name: "Hide assistant" }).click();
    await expect(panel(page)).toHaveAttribute("data-open", "false");
    await reopen(page);
    await expect(panel(page)).toHaveAttribute("data-open", "false");
  });

  test("the Compendium keeps the panel beside its sheet and inspector", async ({ page }) => {
    await openPanel(page);
    await switchWorkspace(page, "Compendium");
    await page.getByTestId("compendium-outline").getByRole("treeitem", { name: "test", exact: true }).click();
    await expect(panel(page)).toHaveAttribute("data-open", "true");
    await expect(page.getByTestId("compendium-inspector")).toBeVisible();
    await expect(editorContent(page)).toBeVisible();
  });

  test("a docked chat follows the open scene until the writer keeps it", async ({ page }) => {
    await openScene(page, "Harbor night");
    await openPanel(page);
    await panel(page).getByTestId("story-new").click();
    // Closed, the Context section still says what the chat follows.
    await expect(panel(page).getByTestId("story-section-context")).toContainText("Harbor night (following)");
    await openContext(panel(page));
    const att = panel(page).getByTestId("story-attachment");
    await expect(att).toHaveCount(1);
    await expect(att).toContainText("Harbor night");
    await expect(att.getByTestId("story-following")).toBeVisible();
    await expect(att.getByTestId("story-pin")).toHaveAttribute("aria-pressed", "true");

    await openScene(page, "Pilings");
    await expect(att).toHaveCount(1);
    await expect(att).toContainText("Pilings");
    await expect(att.getByTestId("story-following")).toBeVisible();

    await att.getByTestId("story-keep").click();
    await expect(panel(page).getByTestId("story-following")).toHaveCount(0);
    await openScene(page, "Lanterns");
    await expect(att).toHaveCount(1);
    await expect(att).toContainText("Pilings");
    // Follow again adds the open scene beside what was kept.
    await panel(page).getByTestId("story-follow").click();
    await expect(att).toHaveCount(2);
    await expect(panel(page).getByTestId("story-attachment").filter({ hasText: "Lanterns" }).getByTestId("story-following")).toBeVisible();
  });

  test("the Chat view is the same session, with rails that collapse", async ({ page }) => {
    await openScene(page, "Harbor night");
    await openPanel(page);
    await panel(page).getByTestId("story-new").click();
    await panel(page).getByTestId("story-composer").fill("Draft that should survive");

    await switchWorkspace(page, "Story chat");
    const chat = page.getByTestId("story-chat");
    await expect(chat).toHaveAttribute("data-placement", "full");
    await expect(chat.getByTestId("story-composer")).toHaveValue("Draft that should survive");
    await expect(chat.getByTestId("story-attachment")).toContainText("Harbor night");

    const sessions = page.getByTestId("story-sessions-rail");
    const context = page.getByTestId("story-context-rail");
    const thread = chat.locator(".thread-col");
    const wide = (await thread.boundingBox())!.width;
    await sessions.getByRole("button", { name: "Hide chats" }).click();
    await expect(sessions.getByTestId("story-new")).toHaveCount(0);
    await context.getByRole("button", { name: "Hide context" }).click();
    await expect(context.getByTestId("story-context-picker")).toHaveCount(0);
    expect((await thread.boundingBox())!.width).toBeGreaterThan(wide + 200);

    await reopen(page);
    await switchWorkspace(page, "Story chat");
    await expect(page.getByTestId("story-sessions-rail").getByRole("button", { name: "Show chats" })).toBeVisible();
    await expect(page.getByTestId("story-context-rail").getByRole("button", { name: "Show context" })).toBeVisible();
    await page.getByTestId("story-context-rail").getByRole("button", { name: "Show context" }).click();
    await expect(page.getByTestId("story-context-picker")).toBeVisible();
  });

  test("the model, window, and answer reserve are set in the panel", async ({ page }) => {
    await openScene(page, "Harbor night");
    await openPanel(page);
    await panel(page).getByTestId("story-new").click();
    const chip = panel(page).getByTestId("story-model-chip");
    await expect(chip).toContainText("xAI");
    await chip.click();
    const model = panel(page).getByTestId("story-model");
    await expect(model).toBeVisible();
    await expect(model.getByText("This chat uses the default provider.")).toBeVisible();

    await chooseOption(model.getByTestId("story-provider"), "anthropic");
    await expect(chip).toContainText("Anthropic · claude-sonnet-5-5");
    await model.getByTestId("story-model-id").fill("claude-haiku-5-5");
    await model.getByTestId("story-model-save").click();
    await expect(chip).toContainText("claude-haiku-5-5");
    await expect(model.getByTestId("story-window")).toContainText("200,000");

    await model.getByTestId("story-window-input").fill("64000");
    await model.getByTestId("story-window-save").click();
    await expect(model.getByTestId("story-window")).toContainText("64,000");
    await expect(model.getByTestId("story-window")).toContainText("your override");

    await model.getByTestId("story-reserve-long").click();
    await expect
      .poll(() =>
        page.evaluate(() => (window as unknown as { __AA_LAST_SET_MODEL__?: unknown }).__AA_LAST_SET_MODEL__ ?? null),
      )
      .toMatchObject({ model: { provider: "anthropic", modelId: "claude-haiku-5-5" }, reserve: "long" });

    await model.getByTestId("story-model-id").fill("mystery-model");
    await model.getByTestId("story-model-save").click();
    await expect(panel(page).getByTestId("story-window-guess")).toContainText("131,072");
    await expect(model.getByTestId("story-window")).toContainText("a guess");

    await model.getByTestId("story-model-default").click();
    await expect(chip).toContainText("xAI");
    await expect(panel(page).getByTestId("story-window-guess")).toHaveCount(0);
    // No key or secret field anywhere in the panel.
    await expect(panel(page).locator('input[type="password"]')).toHaveCount(0);
  });
});

test.describe("Saved providers in Settings", () => {
  test("add a second provider, make it the default, and remove the old one", async ({ page }) => {
    await page.addInitScript(() => {
      (window as unknown as { __aaProviders?: unknown }).__aaProviders = [
        { provider: "xai", modelId: "grok-4.7", hasKey: true, isDefault: true, recentModels: [], modelWindows: {}, mcpAvailable: true },
      ];
    });
    const { installMockTauri } = await import("./mock-tauri.js");
    await page.addInitScript(installMockTauri);
    await page.goto("/?aaWindow=settings&pane=llm");
    const list = page.getByTestId("saved-providers");
    await expect(list.getByTestId("saved-provider")).toHaveCount(1);
    await expect(list.getByTestId("saved-provider").first()).toContainText("Default");

    await page.getByTestId("provider-add").click();
    await expect(page.getByTestId("provider-form-title")).toHaveText("Add a provider");
    await page.getByLabel("Anthropic API key").fill("sk-ant-api-test");
    await page.getByTestId("provider-save").click();
    await expect(list.getByTestId("saved-provider")).toHaveCount(2);
    const anthropic = list.locator('[data-provider="anthropic"]');
    await expect(anthropic).not.toContainText("Default");
    await expect(page.getByText("sk-ant-api-test")).toHaveCount(0);

    await anthropic.getByRole("button", { name: "Make default" }).click();
    await expect(anthropic).toContainText("Default");
    const xai = list.locator('[data-provider="xai"]');
    await expect(xai.getByRole("button", { name: "Remove" })).toBeVisible();
    await expect(anthropic.getByRole("button", { name: "Remove" })).toHaveCount(0);
    await xai.getByRole("button", { name: "Remove" }).click();
    await expect(list.getByTestId("saved-provider")).toHaveCount(1);
  });
});

test.describe("Assistant panel without a model", () => {
  test.beforeEach(async ({ page }) => {
    // A fresh install: Rust lists xAI as the default with no key saved.
    await page.addInitScript(() => {
      (window as unknown as { __aaProviders?: unknown }).__aaProviders = [
        { provider: "xai", modelId: "grok-4.7", hasKey: false, isDefault: true, recentModels: [], modelWindows: {}, mcpAvailable: true },
      ];
    });
    await openUniverse(page);
  });

  test("shows setup guidance instead of a chat that cannot answer", async ({ page }) => {
    await openPanel(page);
    const guide = panel(page).getByTestId("story-chat").getByTestId("model-setup-guide");
    await expect(guide).toBeVisible();
    await expect(guide).toContainText("Set up a model first");
    await expect(panel(page).getByTestId("story-composer")).toHaveCount(0);
    await expect(panel(page).getByTestId("story-context-picker")).toHaveCount(0);
    await expect(panel(page).getByTestId("story-model-chip")).toHaveCount(0);
    // The subscription route points to the MCP server, never a vendor sign-in.
    await expect(guide.getByTestId("model-setup-connections")).toBeVisible();
    await expect(guide.getByRole("button", { name: /sign in/i })).toHaveCount(0);

    await panel(page).getByTestId("assistant-tab-activity").click();
    await expect(panel(page).getByTestId("assistant-activity").getByTestId("model-setup-guide")).toBeVisible();

    await switchWorkspace(page, "Story chat");
    await panel(page).getByTestId("assistant-tab-chat").click();
    const full = page.getByTestId("story-chat").filter({ visible: true });
    await expect(full.getByTestId("model-setup-guide")).toBeVisible();
    await expect(full.getByTestId("story-sessions-rail")).toHaveCount(0);
  });

  test("the chat appears once a provider is saved in Settings", async ({ page }) => {
    await openPanel(page);
    await panel(page).getByTestId("story-chat").getByTestId("model-setup-open").click();
    await expect(page.getByTestId("saved-providers")).toBeVisible();
    // Settings → LLM saved a key (another window in the app); focus comes back.
    await page.evaluate(() => {
      const w = window as unknown as { __aaProviders: { hasKey: boolean; toolCheck?: string }[] };
      w.__aaProviders = w.__aaProviders.map((p) => ({ ...p, hasKey: true, toolCheck: "called" }));
      window.dispatchEvent(new Event("focus"));
    });
    await page.getByRole("button", { name: "Close", exact: true }).click();
    await expect(panel(page).getByTestId("model-setup-guide")).toHaveCount(0);
    await panel(page).getByTestId("story-new").click();
    await expect(panel(page).getByTestId("story-composer")).toBeVisible();
    await expect(panel(page).getByTestId("story-model-chip")).toContainText("xAI");
  });
});
