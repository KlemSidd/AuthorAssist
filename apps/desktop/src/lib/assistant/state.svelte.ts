/** The Assistant panel's per-device layout, shared by the panel and the chat. */
import { loadLayout, saveLayout, type AssistantLayout } from "./layout";

export const assistantLayout = $state<AssistantLayout>(loadLayout());

export function updateLayout(patch: Partial<AssistantLayout>): void {
  Object.assign(assistantLayout, patch);
  saveLayout($state.snapshot(assistantLayout) as AssistantLayout);
}
