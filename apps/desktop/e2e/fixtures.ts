import { expect, test as base } from "@playwright/test";

/**
 * Fails a test that called an IPC command the mock does not handle. The mock
 * reports each one to this process as it happens, so a later reload or
 * navigation cannot clear the record before the check.
 */
export const test = base.extend({
  page: async ({ page }, use) => {
    const unhandled: string[] = [];
    await page.exposeFunction("__aaReportUnhandled", (cmd: string) => {
      unhandled.push(cmd);
    });
    await use(page);
    expect(unhandled, "IPC commands with no mock-tauri handler").toEqual([]);
  },
});

export { expect };
