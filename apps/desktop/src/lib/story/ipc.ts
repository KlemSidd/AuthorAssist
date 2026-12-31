/** Story chat IPC (design § Story chat). Rust owns sessions and the model call. */
import { invoke } from "@tauri-apps/api/core";
import type {
  AgentLevel,
  DirtyFile,
  ModelWindow,
  OutsideToolChoice,
  PackReport,
  ReserveSize,
  RewriteRequest,
  RewriteResult,
  StoryAnchor,
  StoryAttachment,
  StoryCatalog,
  StoryModel,
  StoryPlan,
  StorySession,
  StorySessionKind,
  StorySessionMeta,
} from "../ipc.gen";
import type { SwitchArea } from "./levels";

export function storySessionsList() {
  return invoke<StorySessionMeta[]>("story_sessions_list");
}

/** Plain JSON copies, so a Svelte state proxy never crosses the IPC boundary. */
function plain<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function storySessionCreate(
  title: string,
  attachments: StoryAttachment[],
  kind: StorySessionKind = "chat",
  plan: StoryPlan | null = null,
) {
  return invoke<StorySession>("story_session_create", {
    title,
    attachments: plain(attachments),
    kind,
    plan: plain(plan),
  });
}

/** Point a Snowflake coach session at another plan step. */
export function storySessionSetPlan(id: string, plan: StoryPlan | null) {
  return invoke<StorySession>("story_session_set_plan", { id, plan: plain(plan) });
}

/** The session's provider and model (`null` follows the default) and answer reserve. */
export function storySessionSetModel(id: string, model: StoryModel | null, reserve: ReserveSize) {
  return invoke<StorySession>("story_session_set_model", { id, model: plain(model), reserve });
}

/** Set or clear (`null`) the context window override for one provider and model. */
export function storySetWindow(provider: string, model: string, window: number | null) {
  return invoke<ModelWindow>("story_set_window", { provider, model, window });
}

export function storySessionLoad(id: string) {
  return invoke<StorySession>("story_session_load", { id });
}

export function storySessionSetContext(
  id: string,
  attachments: StoryAttachment[],
  anchor: StoryAnchor | null,
  outsideTools: string[],
) {
  return invoke<StorySession>("story_session_set_context", {
    id,
    attachments: plain(attachments),
    anchor: plain(anchor),
    outsideTools: plain(outsideTools),
  });
}

export function storySessionRename(id: string, title: string) {
  return invoke<StorySession>("story_session_rename", { id, title });
}

export function storySessionDelete(id: string) {
  return invoke<void>("story_session_delete", { id });
}

export function storySources(attachment: StoryAttachment) {
  return invoke<StoryCatalog>("story_sources", { attachment: plain(attachment) });
}

export function storyModelWindow(sessionId: string | null = null) {
  return invoke<ModelWindow>("story_model_window", { sessionId });
}

export function storyPreview(sessionId: string, text: string) {
  return invoke<PackReport>("story_preview", { sessionId, text });
}

export function storySend(
  sessionId: string,
  text: string,
  /** The level for each area with a switch. Rust lowers it to the writer's setting. */
  levels: Partial<Record<SwitchArea, AgentLevel>>,
  dirty: DirtyFile[] = [],
  intent: "summarize" | "summarize-rows" | null = null,
) {
  return invoke<PackReport>("story_send", {
    sessionId,
    text,
    levels,
    dirty: plain(dirty),
    intent,
  });
}

export function storyAbort() {
  return invoke<void>("story_abort");
}

export function storyOutsideTools(kind: StorySessionKind = "chat") {
  return invoke<OutsideToolChoice[]>("story_outside_tools", { kind });
}

/** Selection rewrite (design § Selection rewrite): one model call, no replica write. */
export function rewriteSelection(request: RewriteRequest) {
  return invoke<RewriteResult>("rewrite_selection", { request: plain(request) });
}

export function rewriteAbort() {
  return invoke<void>("rewrite_abort");
}
