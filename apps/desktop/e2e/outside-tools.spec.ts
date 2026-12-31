import { expect, test } from "./fixtures";
import { openContext, openUniverse } from "./helpers";
import { installMockTauri } from "./mock-tauri.js";

const COMMAND =
  "/opt/authorassist/bin/ephemeris-lookup --port 4949 --calendar julian --untruncated-marker";
const SECRET = "ephemeris-secret-value";

test("add, consent, probe, and approve one tool for Workshop", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=outside");
  await expect(page.getByTestId("outside-tools-pane")).toBeVisible();
  await expect(
    page.getByText("Text you allow the agent to send to outside tools leaves AuthorAssist."),
  ).toBeVisible();

  await page.getByLabel("Label").fill("Ephemeris");
  await page.getByLabel("Command").fill(COMMAND);
  await page.getByLabel("Arguments").fill("--verbose");
  await page.getByLabel("Env variable").fill("EPHEMERIS_TOKEN");
  await page.getByLabel("Env value").fill(SECRET);
  await page.getByRole("button", { name: "Review command" }).click();

  const consent = page.getByTestId("outside-consent");
  await expect(consent).toBeVisible();
  await expect(consent).toContainText("This runs code on this computer");
  await expect(consent).toContainText(COMMAND);
  await expect(consent).toContainText("--verbose");
  await expect(consent).toContainText("EPHEMERIS_TOKEN");
  await expect(consent).not.toContainText(SECRET);
  await consent.getByRole("button", { name: "Save server" }).click();
  await expect(consent).toHaveCount(0);
  await expect(page.getByText(SECRET)).toHaveCount(0);
  await expect(page.getByText("Ephemeris", { exact: true })).toBeVisible();
  await expect(page.getByText("Env: EPHEMERIS_TOKEN")).toBeVisible();
  await expect(page.getByTestId("outside-approval")).toHaveText("Per job");

  await page.getByRole("button", { name: "Probe" }).click();
  const probe = page.getByTestId("outside-probe");
  await expect(probe.getByText("Moon phase for a date.")).toBeVisible();
  await expect(probe.getByText("Tide table for a port.")).toBeVisible();
  await expect(probe.getByText('"date"')).toBeVisible();
  await probe.getByRole("checkbox", { name: "moon" }).check();
  await probe.getByRole("button", { name: "Approve selected" }).click();
  await expect(page.getByText("Tools: moon")).toBeVisible();
  await expect(page.getByText("Tools: moon, tide")).toHaveCount(0);

  await page.getByRole("button", { name: "Probe" }).click();
  await expect(page.getByTestId("outside-hash-changed")).toBeVisible();
  await probe.getByRole("checkbox", { name: "moon" }).check();
  await probe.getByRole("button", { name: "Approve selected" }).click();
  await expect(page.getByTestId("outside-hash-changed")).toHaveCount(0);

  await page.evaluate(() => localStorage.setItem("aa-e2e-mcp-client", "1"));
  await openUniverse(page);
  await page.getByRole("button", { name: "Tools" }).click();
  await page.getByTestId("tools-menu").getByRole("menuitem", { name: "Workshop…" }).click();
  const panel = page.getByTestId("assistant-panel");
  await openContext(panel);
  const tools = panel.getByTestId("outside-tools");
  await expect(tools.getByRole("checkbox", { name: "Ephemeris / moon" })).toBeVisible();
  await expect(tools.getByRole("checkbox", { name: "Ephemeris / tide" })).toHaveCount(0);
  // Each-call approvals show in the panel while a turn runs.
  await page.evaluate(() => {
    (window as unknown as { __aaStoryDelay?: number }).__aaStoryDelay = 60_000;
  });
  await panel.getByTestId("story-composer").fill("Moon phase on the lamp night?");
  await panel.getByTestId("story-send").click();
  await expect(panel.getByTestId("story-stop")).toBeVisible();

  await page.waitForFunction(() => {
    const count = (
      window as unknown as { __tauriListenerCount?: (event: string) => number }
    ).__tauriListenerCount?.("job:event");
    return (count ?? 0) > 0;
  });
  await page.evaluate(() => {
    const emit = (
      window as unknown as { __emitTauri?: (event: string, payload: unknown) => void }
    ).__emitTauri;
    emit?.("job:event", {
      type: "tool_approval_needed",
      callId: "call_e2e",
      server: "Ephemeris",
      tool: "moon",
      argsPreview: "date: the lamp",
    });
  });
  const approval = panel.getByTestId("tool-approval");
  await expect(approval).toContainText("Ephemeris");
  await expect(approval).toContainText("moon");
  await expect(approval).toContainText("date: the lamp");
  await approval.getByRole("button", { name: "Deny" }).click();
  await expect(page.getByTestId("tool-approval")).toHaveCount(0);
});

test("confirm each call is saved on the server", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=outside");
  await page.getByLabel("Label").fill("Ephemeris");
  await page.getByLabel("Command").fill("/opt/authorassist/bin/ephemeris-lookup");
  await page.getByRole("checkbox", { name: "Confirm each call" }).check();
  await page.getByRole("button", { name: "Review command" }).click();
  await page.getByTestId("outside-consent").getByRole("button", { name: "Save server" }).click();
  await expect(page.getByTestId("outside-approval")).toHaveText("Each call");

  await page.getByRole("button", { name: "Edit" }).click();
  await expect(page.getByRole("checkbox", { name: "Confirm each call" })).toBeChecked();
  await page.getByRole("checkbox", { name: "Confirm each call" }).uncheck();
  await page.getByRole("button", { name: "Review command" }).click();
  await expect(page.getByTestId("outside-consent")).toHaveCount(0);
  await expect(page.getByTestId("outside-approval")).toHaveText("Per job");
});
