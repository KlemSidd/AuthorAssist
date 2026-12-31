import { history, defaultKeymap, historyKeymap } from "@codemirror/commands";
import { indentOnInput } from "@codemirror/language";
import { lintKeymap } from "@codemirror/lint";
import { searchKeymap } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import {
  drawSelection,
  dropCursor,
  EditorView,
  highlightSpecialChars,
  keymap,
} from "@codemirror/view";
import { completionKeymap } from "@codemirror/autocomplete";

/**
 * What a manuscript page keeps from a code editor: history, find, the caret,
 * and the selection. Line numbers, the fold gutter, the active-line bar,
 * and rectangular selection stay out.
 */
export const pageSetup = [
  highlightSpecialChars(),
  history(),
  drawSelection(),
  dropCursor(),
  EditorState.allowMultipleSelections.of(true),
  indentOnInput(),
  keymap.of([
    ...defaultKeymap,
    ...searchKeymap,
    ...historyKeymap,
    ...completionKeymap,
    ...lintKeymap,
  ]),
];

/** The text column. 66ch sits inside a 60–72 character reading measure. */
export const pageMeasure = EditorView.theme({
  ".cm-content": {
    maxWidth: "66ch",
    marginLeft: "auto",
    marginRight: "auto",
    paddingTop: "2.75rem",
    paddingBottom: "4.5rem",
  },
  ".cm-line": {
    padding: "0",
  },
});
