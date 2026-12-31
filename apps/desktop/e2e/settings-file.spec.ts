import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(installMockTauri);
});

test("Export settings leaves contact details out until ticked", async ({ page }) => {
  await page.goto("/?aaWindow=settings");
  await page.getByRole("button", { name: "Settings file" }).click();
  const pane = page.getByTestId("settings-export");
  await expect(pane).toContainText("lan (local-model)");
  await expect(pane).toContainText("Bucket novels");
  const button = pane.getByRole("button", { name: "Export settings…" });
  await button.click();
  await expect(pane.getByRole("status")).toContainText("Exported to");
  expect(await page.evaluate("window.__lastSettingsExport")).toMatchObject({ contact: false });
  await pane.getByTestId("settings-export-contact").click();
  await button.click();
  await expect
    .poll(() => page.evaluate("window.__lastSettingsExport"))
    .toMatchObject({ contact: true });
});

test("Export settings says so when there is nothing to export", async ({ page }) => {
  await page.addInitScript(() => {
    (window as unknown as Record<string, unknown>).__aaSettingsSummary = {
      methods: [],
      models: [],
      backup: "",
      hasContact: false,
      notes: [],
    };
  });
  await page.goto("/?aaWindow=settings&pane=file");
  const pane = page.getByTestId("settings-export");
  await expect(pane).toContainText("There is nothing to export yet.");
  await expect(pane.getByRole("button", { name: "Export settings…" })).toBeDisabled();
});

test("Import settings shows the changes first and imports only the ticked parts", async ({ page }) => {
  await page.goto("/?aaWindow=settings&pane=file");
  const pane = page.getByTestId("settings-import");
  await pane.getByRole("button", { name: "Import settings…" }).click();
  const preview = page.getByTestId("settings-import-preview");
  await expect(preview).toContainText("Replaces your version on this device.");
  await expect(preview).toContainText("Not imported lan: This device has a key for it");
  expect(await page.evaluate("window.__lastSettingsImport")).toBeUndefined();

  await preview.getByRole("checkbox", { name: "Contact details" }).click();
  await preview.getByRole("button", { name: "Import", exact: true }).click();
  await expect(page.getByTestId("settings-import-result")).toContainText(
    "Still need a key on this computer: anthropic.",
  );
  expect(await page.evaluate("window.__lastSettingsImport")).toMatchObject({
    hash: "h1",
    sections: ["methods", "models"],
  });
  await expect(preview).toHaveCount(0);
});

test("Import settings refuses another file and offers nothing when nothing changes", async ({ page }) => {
  await page.goto("/?aaWindow=settings&pane=file");
  const set = (value: unknown) =>
    page.evaluate((v) => {
      (window as unknown as Record<string, unknown>).__aaSettingsPreview = v;
    }, value);
  const choose = page.getByRole("button", { name: "Import settings…" });
  await set("bad");
  await choose.click();
  await expect(page.getByRole("alert")).toContainText("not an AuthorAssist settings file");
  await set([{ section: "models", label: "xai", effect: "same", detail: "grok-4" }]);
  await choose.click();
  const preview = page.getByTestId("settings-import-preview");
  await expect(preview).toContainText("There is nothing to import.");
  await expect(preview.getByRole("button", { name: "Import", exact: true })).toBeDisabled();
});
