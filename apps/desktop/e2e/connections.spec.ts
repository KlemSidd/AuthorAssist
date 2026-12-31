import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";
import { chooseOption } from "./helpers";

test("a connection token can be copied again, then revoke removes the row", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=connections");
  await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "MCP server", exact: true })).toBeVisible();
  await expect(page.getByTestId("connections-pane")).toBeVisible();
  await expect(page.getByTestId("books-outline")).toHaveCount(0);

  await page.getByLabel("Label").fill("Cursor");
  await page.getByRole("button", { name: "Create connection" }).click();

  const snippet = page.getByTestId("connection-snippet");
  await expect(snippet).toBeVisible();
  const text = await snippet.innerText();
  const token = text.match(/aamcp_[0-9a-f]{64}/)?.[0];
  expect(token).toBeTruthy();
  expect(text).toContain("AUTHORASSIST_MCP_TOKEN");
  expect(text).toContain("authorassist-mcp");
  await expect(page.getByRole("tab", { name: "Claude Desktop" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tab", { name: "Cursor" })).toHaveAttribute("aria-selected", "false");
  await expect(page.getByTestId("connection-where")).toContainText("claude_desktop_config.json");
  await expect(page.getByTestId("connection-json")).toHaveCount(1);
  await expect(snippet).toContainText("You can open it again from this connection.");

  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByTestId("copy-note")).toHaveText("Copied.");
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain(token!);
  expect(copied).toContain("mcpServers");

  await page.getByRole("tab", { name: "Cursor" }).click();
  await expect(page.getByRole("tab", { name: "Cursor" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tab", { name: "Claude Desktop" })).toHaveAttribute("aria-selected", "false");
  await expect(page.getByTestId("connection-where")).toContainText("~/.cursor/mcp.json");
  await expect(page.getByTestId("copy-note")).toHaveCount(0);

  for (const [tab, where, shape] of [
    ["Claude Code", "terminal", "claude mcp add"],
    ["Codex", "~/.codex/config.toml", "[mcp_servers.authorassist]"],
    ["Gemini CLI", "~/.gemini/settings.json", "mcpServers"],
    ["Grok CLI", "~/.grok/config.toml", "[mcp_servers.authorassist]"],
  ] as const) {
    await page.getByRole("tab", { name: tab }).click();
    await expect(page.getByTestId("connection-where")).toContainText(where);
    await expect(page.getByTestId("connection-json")).toContainText(shape);
    await expect(page.getByTestId("connection-json")).toContainText(token!);
  }

  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByTestId("connection-snippet")).toHaveCount(0);
  await expect(page.getByText(token!)).toHaveCount(0);

  await page.getByRole("button", { name: "LLM", exact: true }).click();
  await page.getByRole("button", { name: "MCP server", exact: true }).click();
  await expect(page.getByTestId("connections-pane")).toBeVisible();
  await expect(page.getByText(token!)).toHaveCount(0);
  await expect(page.getByText("Cursor")).toBeVisible();
  await expect(page.getByText("Created 2026-11-15T00:00:00Z")).toBeVisible();
  await expect(page.getByText("Uses the permissions below.")).toBeVisible();

  await page.getByRole("button", { name: "Show configuration for Cursor" }).click();
  const again = page.getByTestId("connection-snippet");
  await expect(again).toBeVisible();
  await expect(again).toContainText("Configuration for Cursor. Paste it into another tool.");
  await expect(page.getByTestId("connection-json")).toContainText(token!);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByTestId("connection-snippet")).toHaveCount(0);
  await expect(page.getByText(token!)).toHaveCount(0);

  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByLabel("Label").fill("Cursor desk");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Cursor desk")).toBeVisible();
  await expect(page.getByText("Connection updated.")).toBeVisible();
  await expect(page.getByText(token!)).toHaveCount(0);

  page.once("dialog", (dialog) => {
    void dialog.accept();
  });
  await page.getByRole("button", { name: "Revoke" }).click();
  await expect(page.getByText("Cursor desk")).toHaveCount(0);
  await expect(page.getByText("No connections yet.")).toBeVisible();
});

test("loopback HTTP is offered only while the server is listening", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=connections");
  await expect(page.getByTestId("connections-pane")).toBeVisible();
  await expect(page.getByRole("switch", { name: "Loopback HTTP" })).toHaveCount(0);

  await page.getByRole("switch", { name: "Listen for outside apps" }).click();
  const http = page.getByRole("switch", { name: "Loopback HTTP" });
  await expect(http).toBeVisible();
  await expect(http).not.toBeChecked();
  await http.check();
  await expect(page.getByLabel("HTTP port")).toHaveValue("8756");
  await expect(page.getByText("Listens on 127.0.0.1 only.")).toBeVisible();

  await page.getByLabel("Label").fill("Cursor");
  await page.getByRole("button", { name: "Create connection" }).click();
  const snippet = page.getByTestId("connection-snippet");
  await expect(snippet).toContainText("http://127.0.0.1:8756/mcp");
  await expect(snippet).toContainText(/Authorization: Bearer aamcp_[0-9a-f]{64}/);
});

test("the page says what connections may do and links to Agent permissions", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=connections");
  const may = page.getByTestId("connections-may");
  await expect(may).toHaveText("Connections can read every area and change nothing.");
  const pane = page.getByTestId("connections-pane");
  await expect(pane.getByRole("combobox")).toHaveCount(0);

  await pane.getByRole("button", { name: "Agent permissions" }).click();
  await expect(page.getByRole("heading", { name: "Agent permissions", exact: true })).toBeVisible();
  await chooseOption(page.getByRole("combobox", { name: "Jobs, MCP connections" }), "act");
  await chooseOption(page.getByRole("combobox", { name: "Manuscript, MCP connections" }), "propose");
  await chooseOption(page.getByRole("combobox", { name: "Compendium, MCP connections" }), "off");
  await page.getByTestId("agent-mcp-off").getByRole("button", { name: "MCP server" }).click();
  await expect(may).toHaveText(
    "Connections can act in Jobs, propose changes in Manuscript, and only read the other 10 areas. Off: Compendium.",
  );
});

test("a damaged permissions file is named on the MCP server page", async ({ page }) => {
  await page.addInitScript(() => {
    (window as unknown as { __aaGrantsDamaged: string[] }).__aaGrantsDamaged = ["mcp"];
  });
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=connections");
  await expect(page.getByTestId("connections-may")).toContainText("could not be read, so every area is Off");
});
