/**
 * Whether the in-app model route can answer (design § Model access, § In-panel
 * configuration). Rust always lists a default provider, even on a fresh
 * install where nothing is set up, so "a provider exists" is not "a model is
 * ready". The panel reads this before it offers a composer.
 */
import type { ProviderStatus } from "../ipc";

export type Readiness =
  /** The provider list has not arrived yet. Show nothing rather than a guess. */
  | { state: "loading" }
  /** No saved provider has a key or an endpoint. */
  | { state: "none"; subscriptionRoute: boolean }
  /** This chat's provider is not set up, but another one is. */
  | { state: "missing"; provider: string }
  /** Set up, and its last connection test failed. A warning, not a block. */
  | { state: "failed"; provider: string; message: string }
  /** Set up. `untested` when no connection test has run since it was saved. */
  | { state: "ready"; provider: string; untested: boolean };

const NAMES: Record<string, string> = {
  xai: "xAI",
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  openrouter: "OpenRouter",
  "amazon-bedrock": "Amazon Bedrock",
  custom: "Custom endpoint",
};

/** A provider id as the writer reads it. */
export function providerName(id: string): string {
  return NAMES[id] ?? id;
}

/**
 * @param providers Saved providers, or null while they load.
 * @param chosen This chat's provider, or null for the default.
 */
export function readiness(providers: ProviderStatus[] | null, chosen: string | null = null): Readiness {
  if (providers == null) return { state: "loading" };
  const ready = providers.filter((p) => p.hasKey);
  if (ready.length === 0) {
    // The MCP server is the only route for a subscription; Android has none.
    const subscriptionRoute = providers.length === 0 || providers.some((p) => p.mcpAvailable !== false);
    return { state: "none", subscriptionRoute };
  }
  const want = chosen ?? (providers.find((p) => p.isDefault) ?? ready.at(0))?.provider ?? "";
  const p = providers.find((x) => x.provider === want);
  if (!p || !p.hasKey) return { state: "missing", provider: want };
  if (p.toolCheck === "failed") {
    return { state: "failed", provider: p.provider, message: p.toolCheckMessage || "no answer" };
  }
  return { state: "ready", provider: p.provider, untested: p.toolCheck == null };
}
