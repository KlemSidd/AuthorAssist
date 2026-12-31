import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";

test("Sync settings offer SSH next to HTTPS", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=sync-config");
  await expect(page.getByLabel("Remote URL (HTTPS or SSH)")).toBeVisible();
  await expect(page.getByRole("heading", { name: "HTTPS credentials" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "SSH", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose private key file…" })).toBeVisible();
  await expect(page.getByText("Sync asks your ssh-agent first")).toBeVisible();
  await expect(page.getByText("None yet.")).toBeVisible();
});

test("an unknown SSH host is trusted only after the writer sees its fingerprint", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.addInitScript(() => {
    (window as unknown as { __sshPending: unknown }).__sshPending = {
      host: "backup.example:2222",
      keyType: "ssh-ed25519",
      fingerprint: "SHA256:abcDEFfingerprint",
    };
  });
  await page.goto("/?aaWindow=sync-config");
  const prompt = page.getByRole("alert").filter({ hasText: "New SSH server" });
  await expect(prompt).toContainText("backup.example:2222");
  await expect(prompt).toContainText("SHA256:abcDEFfingerprint");
  await prompt.getByRole("button", { name: "Trust this server" }).click();
  await expect(prompt).toHaveCount(0);
  await expect(page.locator(".hosts")).toContainText("backup.example:2222");
});
