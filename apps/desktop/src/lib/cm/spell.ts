import { forceLinting, linter, type Diagnostic } from "@codemirror/lint";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { spellAddWord, spellLint, type SpellHit } from "../ipc";

/** The OS dictionary does not know this book's names, and it differs on every desktop. */
export const noBrowserSpellcheck = EditorView.contentAttributes.of({
  spellcheck: "false",
  autocorrect: "off",
  autocapitalize: "off",
});

/** A clicked suggestion is a writer edit, so attribution records it as `user`. */
export function applySpellSuggestion(view: EditorView, from: number, to: number, insert: string) {
  view.dispatch({
    changes: { from, to, insert },
    userEvent: "input",
  });
}

export function diagnosticsFromHits(hits: SpellHit[], docLength: number): Diagnostic[] {
  const out: Diagnostic[] = [];
  for (const hit of hits) {
    if (!Number.isInteger(hit.from) || !Number.isInteger(hit.to)) {
      continue;
    }
    if (hit.from < 0 || hit.to <= hit.from || hit.to > docLength) {
      continue;
    }
    const suggestions = (hit.suggestions ?? []).filter((word) => word && word !== hit.word);
    const message =
      suggestions.length === 1
        ? `Unknown word “${hit.word}”. Did you mean ${suggestions[0]}?`
        : `Unknown word “${hit.word}”.`;
    out.push({
      from: hit.from,
      to: hit.to,
      severity: "info",
      markClass: "cm-spelling",
      message,
      actions: [
        ...suggestions.map((suggestion) => ({
          name: suggestion,
          apply(view: EditorView, from: number, to: number) {
            applySpellSuggestion(view, from, to, suggestion);
          },
        })),
        {
          name: "Add to dictionary",
          apply(view: EditorView, from: number, to: number) {
            const word = view.state.sliceDoc(from, to);
            void spellAddWord(word).finally(() => forceLinting(view));
          },
        },
      ],
    });
  }
  return out;
}

export function spellLinter(extraWords: string[], textOf: () => string): Extension {
  const extra = extraWords;
  return linter(
    async (view) => {
      const text = textOf();
      if (!text.trim()) {
        return [];
      }
      try {
        const hits = await spellLint(text, extra);
        return diagnosticsFromHits(hits, view.state.doc.length);
      } catch {
        return [];
      }
    },
    { delay: 500 },
  );
}
