import { linter, type Diagnostic } from "@codemirror/lint";

export type IndexTag = { name: string; handle: string };

const REF_KEYS =
  /^(pov|focus|char|plot|time|location|object|entity|custom|mention|story)$/i;

type Span = { name: string; from: number; to: number };

export function diagnosticsFor(
  text: string,
  indexTags: IndexTag[],
  handle: string | null,
): Diagnostic[] {
  const elsewhere = new Set(
    indexTags.filter((t) => t.handle !== handle).map((t) => t.name),
  );
  const defs: Span[] = [];
  const refs: Span[] = [];

  const lines = text.split("\n");
  let offset = 0;
  for (const line of lines) {
    const trimmed = line.trimStart();
    if (!trimmed.startsWith("%") && trimmed.startsWith("@")) {
      const indent = line.length - trimmed.length;
      const match = trimmed.match(/^@([A-Za-z]+):\s*(.*)$/);
      if (match) {
        const kw = match[1];
        const rest = match[2];
        if (kw !== undefined && rest !== undefined) {
          const restFrom = offset + indent + trimmed.length - rest.length;
          if (kw.toLowerCase() === "tag") {
            const name = rest.split("|")[0]?.trim() ?? "";
            if (name) {
              const pad = rest.length - rest.trimStart().length;
              defs.push({ name, from: restFrom + pad, to: restFrom + pad + name.length });
            }
          } else if (REF_KEYS.test(kw)) {
            let cursor = 0;
            for (const raw of rest.split(",")) {
              const name = (raw.split("|")[0] ?? "").trim();
              if (name) {
                const pad = raw.length - raw.trimStart().length;
                const from = restFrom + cursor + pad;
                refs.push({ name, from, to: from + name.length });
              }
              cursor += raw.length + 1;
            }
          }
        }
      }
    }
    offset += line.length + 1;
  }

  const localCounts = new Map<string, number>();
  for (const def of defs) {
    localCounts.set(def.name, (localCounts.get(def.name) ?? 0) + 1);
  }
  const known = new Set([...elsewhere, ...localCounts.keys()]);

  const diags: Diagnostic[] = [];
  for (const def of defs) {
    if ((localCounts.get(def.name) ?? 0) > 1 || elsewhere.has(def.name)) {
      diags.push({
        from: def.from,
        to: def.to,
        severity: "warning",
        message: `Tag "${def.name}" is not unique in this book`,
      });
    }
  }
  for (const ref of refs) {
    if (!known.has(ref.name)) {
      diags.push({
        from: ref.from,
        to: ref.to,
        severity: "warning",
        message: `Unknown tag "${ref.name}"`,
      });
    }
  }
  return diags;
}

export function manuscriptLinter(
  indexTags: IndexTag[] = [],
  handle: string | null = null,
) {
  return linter((view) =>
    diagnosticsFor(view.state.doc.toString(), indexTags, handle),
  );
}
