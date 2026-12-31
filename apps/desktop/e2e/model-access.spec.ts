import { expect, test } from "./fixtures";
import { installMockTauri } from "./mock-tauri.js";

test("the LLM pane names both routes, links to the MCP server, and tests tool calling", async ({ page }) => {
  await page.addInitScript(installMockTauri);
  await page.goto("/?aaWindow=settings&pane=llm");
  await expect(page.getByRole("heading", { name: "Writing model" })).toBeVisible();

  const routes = page.getByTestId("model-routes");
  await expect(routes).toContainText("use your API key or a local model");

  await page.getByTestId("provider-test").click();
  await expect(page.getByTestId("tool-check")).toHaveText("Connected. This model called the test tool.");

  await routes.getByRole("button", { name: "Settings → MCP server" }).click();
  await expect(page.getByTestId("connections-pane")).toBeVisible();
});
