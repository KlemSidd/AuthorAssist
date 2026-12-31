import { autocompletion, type CompletionContext } from "@codemirror/autocomplete";

export const NW_KEYWORDS = [
  "tag",
  "pov",
  "focus",
  "char",
  "plot",
  "time",
  "location",
  "object",
  "entity",
  "custom",
  "mention",
  "story",
] as const;

export function completeManuscript(tags: string[]) {
  return (context: CompletionContext) => {
    const line = context.state.doc.lineAt(context.pos);
    const before = line.text.slice(0, context.pos - line.from);
    if (!before.startsWith("@")) {
      return null;
    }
    const onlyAt = before.match(/^@([A-Za-z]*)$/);
    if (onlyAt) {
      const q = (onlyAt[1] ?? "").toLowerCase();
      const options = [
        ...NW_KEYWORDS.filter((k) => k.startsWith(q)).map((k) => ({
          label: `@${k}`,
          apply: `@${k}: `,
          type: "keyword" as const,
        })),
        ...tags
          .filter((t) => t.toLowerCase().startsWith(q))
          .map((t) => ({
            label: `@tag: ${t}`,
            apply: `@tag: ${t}`,
            type: "class" as const,
          })),
      ];
      return { from: line.from, options, validFor: /^@\w*$/ };
    }
    const afterKw = before.match(/^@[A-Za-z]+:\s*(.*)$/);
    if (afterKw) {
      const last = (afterKw[1] ?? "").split(",").pop()?.trim() ?? "";
      const q = last.toLowerCase();
      const from = context.pos - last.length;
      const options = tags
        .filter((t) => t.toLowerCase().startsWith(q))
        .map((t) => ({ label: t, type: "class" as const }));
      if (options.length === 0) {
        return null;
      }
      return { from, options };
    }
    return null;
  };
}

export function manuscriptAutocompletion(tags: string[] = []) {
  return autocompletion({ override: [completeManuscript(tags)] });
}
