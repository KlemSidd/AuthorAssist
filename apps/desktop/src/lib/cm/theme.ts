import { EditorView } from "@codemirror/view";

/** Editor colors come from the visual-system tokens, so a theme switch repaints without a reload. */
export const writingTheme = EditorView.theme({
  "&": {
    colorScheme: "inherit",
    backgroundColor: "var(--aa-paper)",
    color: "var(--aa-ink)",
    height: "100%",
    fontSize: "var(--aa-text-lg)",
  },
  ".cm-scroller": {
    backgroundColor: "var(--aa-paper)",
    overflow: "auto",
    fontFamily: "var(--aa-font-prose)",
    lineHeight: "1.7",
  },
  ".cm-content": {
    fontFamily: "var(--aa-font-prose)",
    caretColor: "var(--aa-ink)",
    lineHeight: "1.7",
  },
  ".aa-heading": {
    fontFamily: "var(--aa-font-prose)",
    fontWeight: "600",
    fontSize: "1.35em",
    lineHeight: "1.35",
  },
  "&.cm-focused .cm-cursor": { borderLeftColor: "var(--aa-ink)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": {
    backgroundColor: "var(--aa-selected)",
  },
  ".cm-deletedChunk": { backgroundColor: "var(--aa-delete)" },
  ".cm-changedLine": { backgroundColor: "var(--aa-insert)" },
  ".cm-spelling": {
    backgroundColor: "transparent",
    textDecoration: "underline wavy var(--aa-danger)",
    textUnderlineOffset: "0.15em",
  },
});

/** Chunk actions and the incoming lines. Loaded after the merge view so it wins. */
export const mergePage = EditorView.theme({
  "& .cm-changedLine": {
    backgroundColor: "var(--aa-insert)",
  },
  "& .cm-deletedChunk": {
    backgroundColor: "transparent",
  },
  "& .cm-deletedLine": {
    backgroundColor: "var(--aa-delete)",
  },
  "& .cm-changedText": {
    background: "transparent",
    borderBottom: "0.12em solid var(--aa-accent)",
  },
  "& .cm-deletedChunk .cm-chunkButtons": {
    display: "flex",
    justifyContent: "flex-end",
    gap: "0.35rem",
  },
  "& .cm-deletedChunk .cm-chunkButtons button": {
    fontFamily: "var(--aa-font-ui)",
    fontSize: "var(--aa-text-sm)",
    lineHeight: "1.2",
    color: "var(--aa-ink)",
    backgroundColor: "transparent",
  },
  "& .cm-deletedChunk .cm-chunkButtons button.primary": {
    color: "var(--aa-accent-ink)",
    backgroundColor: "var(--aa-accent)",
    fontWeight: "600",
    borderRadius: "var(--aa-radius-md)",
    padding: "0.35rem 0.75rem",
  },
});
