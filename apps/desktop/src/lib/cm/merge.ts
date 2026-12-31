//! Unified merge view for patches and git conflicts.
//! `getChunks` returns `{ chunks, side } | null`, not an array.

import { EditorView } from "@codemirror/view";
import { acceptChunk, getChunks, rejectChunk, unifiedMergeView } from "@codemirror/merge";
import { manuscript } from "@authorassist/nw-language";
import { pageMeasure, pageSetup } from "./pageSetup";
import { mergePage, writingTheme } from "./theme";

export const SCENE_PATCH_FIXTURE = {
  path: "books/the-wake/content/bbbbbbbbbbbbb.nwd",
  original: `# Harbor

@tag: Mara | Mara Sen

%Short: Navigator of the Emberwake.

Mara grew up on the harbor cranes.
She still signed the log as navigator.
`,
  proposed: `# Harbor

@tag: Mara | Mara Sen

%Short: Captain of the Emberwake.

Mara grew up on the harbor cranes.
She signed the log as captain now.
`,
};

function chunkButton(type: "accept" | "reject", action: (event: MouseEvent) => void): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = type === "accept" ? "primary" : "tool";
  button.textContent = type === "accept" ? "Accept" : "Reject";
  button.onmousedown = action;
  return button;
}

export function mergeExtensions(original: string) {
  return [
    pageSetup,
    pageMeasure,
    manuscript(),
    writingTheme,
    EditorView.lineWrapping,
    unifiedMergeView({
      original,
      mergeControls: chunkButton,
      highlightChanges: true,
    }),
    mergePage,
  ];
}

/** `original` is the current file (ours); `proposed` is the incoming doc. */
export function mountMerge(
  parent: HTMLElement,
  original: string,
  proposed: string,
): EditorView {
  return new EditorView({
    parent,
    doc: proposed,
    extensions: mergeExtensions(original),
  });
}

export function chunksOf(state: EditorView["state"]) {
  const { chunks } = getChunks(state) ?? { chunks: [] };
  return chunks;
}

/** Accept remaining hunks. Re-reads chunks after each accept so positions stay valid. */
export function acceptRemaining(view: EditorView): number {
  let accepted = 0;
  for (;;) {
    const { chunks } = getChunks(view.state) ?? { chunks: [] };
    if (chunks.length === 0) {
      return accepted;
    }
    const chunk = chunks[0];
    if (!chunk || !acceptChunk(view, chunk.fromB)) {
      return accepted;
    }
    accepted += 1;
  }
}

export function rejectChunkAt(view: EditorView, pos: number): boolean {
  return rejectChunk(view, pos);
}

export function resolvedText(view: EditorView): string {
  return view.state.doc.toString();
}

export function isMergeUserEvent(tr: { isUserEvent: (type: string) => boolean }): boolean {
  return tr.isUserEvent("accept") || tr.isUserEvent("revert");
}
