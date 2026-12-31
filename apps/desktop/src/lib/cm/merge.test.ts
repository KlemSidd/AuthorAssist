import { EditorView } from "@codemirror/view";
import { getChunks } from "@codemirror/merge";
import { afterEach, describe, expect, it } from "vitest";
import {
  SCENE_PATCH_FIXTURE,
  acceptRemaining,
  chunksOf,
  mergeExtensions,
  rejectChunkAt,
  resolvedText,
} from "./merge";

function viewFor(original: string, proposed: string) {
  return new EditorView({
    doc: proposed,
    extensions: mergeExtensions(original),
  });
}

describe("unified merge view", () => {
  let view: EditorView | undefined;

  afterEach(() => {
    view?.destroy();
    view = undefined;
  });

  it("getChunks returns { chunks, side }, not an array", () => {
    view = viewFor("alpha\n", "alpha\nbeta\n");
    const result = getChunks(view.state);
    expect(result).not.toBeNull();
    expect(Array.isArray(result)).toBe(false);
    expect(Array.isArray(result?.chunks)).toBe(true);
  });

  it("finds changed chunks in the scene fixture", () => {
    view = viewFor(SCENE_PATCH_FIXTURE.original, SCENE_PATCH_FIXTURE.proposed);
    const chunks = chunksOf(view.state);
    expect(chunks.length).toBeGreaterThan(0);
    expect(resolvedText(view)).toBe(SCENE_PATCH_FIXTURE.proposed);
  });

  it("accept remaining clears chunks and keeps the proposed text", () => {
    view = viewFor(SCENE_PATCH_FIXTURE.original, SCENE_PATCH_FIXTURE.proposed);
    const n = acceptRemaining(view);
    expect(n).toBeGreaterThan(0);
    expect(chunksOf(view.state)).toHaveLength(0);
    expect(resolvedText(view)).toBe(SCENE_PATCH_FIXTURE.proposed);
  });

  it("rejectChunk restores original for that hunk", () => {
    view = viewFor("one\n", "one\ntwo\n");
    const chunks = chunksOf(view.state);
    expect(chunks.length).toBeGreaterThan(0);
    expect(rejectChunkAt(view, chunks[0].fromB)).toBe(true);
    expect(resolvedText(view)).toBe("one\n");
    expect(chunksOf(view.state)).toHaveLength(0);
  });

  it("equal documents have no chunks", () => {
    view = viewFor("same\n", "same\n");
    expect(chunksOf(view.state)).toHaveLength(0);
    expect(acceptRemaining(view)).toBe(0);
  });
});
