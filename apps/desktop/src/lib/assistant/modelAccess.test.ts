import { describe, expect, it } from "vitest";
import type { ProviderStatus } from "../ipc";
import { providerName, readiness } from "./modelAccess";

function p(over: Partial<ProviderStatus>): ProviderStatus {
  return { provider: "xai", modelId: "grok-4.7", hasKey: false, isDefault: true, mcpAvailable: true, ...over } as ProviderStatus;
}

describe("model readiness", () => {
  it("waits for the list before deciding", () => {
    expect(readiness(null)).toEqual({ state: "loading" });
  });

  it("treats a fresh install's listed default as nothing set up", () => {
    // Rust lists xAI as the default even when no key was ever saved.
    expect(readiness([p({})])).toEqual({ state: "none", subscriptionRoute: true });
  });

  it("leaves out the subscription route where there is no MCP server", () => {
    expect(readiness([p({ mcpAvailable: false })])).toEqual({ state: "none", subscriptionRoute: false });
  });

  it("is ready with a key, and says when it was never tested", () => {
    expect(readiness([p({ hasKey: true })])).toEqual({ state: "ready", provider: "xai", untested: true });
    expect(readiness([p({ hasKey: true, toolCheck: "called" })])).toEqual({ state: "ready", provider: "xai", untested: false });
  });

  it("warns about a failed test without blocking", () => {
    expect(readiness([p({ hasKey: true, toolCheck: "failed", toolCheckMessage: "connection refused" })])).toEqual({
      state: "failed",
      provider: "xai",
      message: "connection refused",
    });
  });

  it("flags a chat whose own provider is not set up while another is", () => {
    const list = [p({ hasKey: true, toolCheck: "called" }), p({ provider: "anthropic", isDefault: false })];
    expect(readiness(list, "anthropic")).toEqual({ state: "missing", provider: "anthropic" });
    expect(readiness(list, null).state).toBe("ready");
  });

  it("names providers as the writer reads them", () => {
    expect(providerName("custom")).toBe("Custom endpoint");
    expect(providerName("unknown-id")).toBe("unknown-id");
  });
});
