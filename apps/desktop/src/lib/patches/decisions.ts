/** Names for proposal sentences. Paths stay out of the sentence when a name is missing. */
export type DocNames = {
  byPath: Record<string, string>;
  byEntry: Record<string, string>;
};

export type FindingNote = {
  severity?: string | null;
  message?: string | null;
  compendiumId?: string | null;
  line?: number | null;
  path?: string | null;
};

export type ProposalShape = {
  kind: string;
  status: string;
  summary?: string | null;
  files: { path: string }[];
  findings?: FindingNote[] | null;
};

function norm(path: string): string {
  return path.replace(/\\/g, "/");
}

export function nameForPath(path: string, names: DocNames): string | null {
  const rel = norm(path);
  if (names.byPath[rel]) {
    return names.byPath[rel];
  }
  const base = rel.split("/").pop() ?? "";
  const id = base.replace(/\.(json|nwd)$/i, "");
  if (id && names.byEntry[id]) {
    return names.byEntry[id];
  }
  return null;
}

function namedPlaces(paths: string[], names: DocNames): string[] {
  const found: string[] = [];
  for (const path of paths) {
    const name = nameForPath(path, names);
    if (name && !found.includes(name)) {
      found.push(name);
    }
  }
  return found;
}

function joinPlaces(found: string[], fallback: string): string {
  if (found.length === 0) {
    return fallback;
  }
  const first = found[0];
  const second = found[1];
  if (!first) {
    return fallback;
  }
  if (found.length === 1) {
    return first;
  }
  if (found.length === 2 && second) {
    return `${first} and ${second}`;
  }
  return `${first} and ${found.length - 1} others`;
}

function fallbackPlace(kind: string): string {
  if (kind === "compendium") {
    return "this entry";
  }
  if (kind === "finding") {
    return "this passage";
  }
  if (kind === "structure") {
    return "the project";
  }
  return "this scene";
}

function placeFor(record: ProposalShape, names: DocNames): string {
  const fromFiles = namedPlaces(
    record.files.map((file) => file.path),
    names,
  );
  if (fromFiles.length > 0) {
    return joinPlaces(fromFiles, fallbackPlace(record.kind));
  }
  const id = record.findings?.find((finding) => finding.compendiumId)?.compendiumId;
  if (id) {
    return names.byEntry[id] ?? id;
  }
  return fallbackPlace(record.kind);
}

function severityLead(severity?: string | null): string {
  switch ((severity ?? "info").toLowerCase()) {
    case "warning":
      return "A warning:";
    case "error":
      return "An error:";
    default:
      return "A note:";
  }
}

function finish(note: string): string {
  const text = note.trim() || "Something here needs a look.";
  return /[.!?]$/.test(text) ? text : `${text}.`;
}

export function findingSentence(note: FindingNote, names: DocNames): string {
  const entry = note.compendiumId
    ? (names.byEntry[note.compendiumId] ?? note.compendiumId)
    : null;
  const doc = note.path ? nameForPath(note.path, names) : null;
  const passage = entry ?? doc ?? "This passage";
  const where = note.line && note.line > 0 ? `${passage}, line ${note.line}` : passage;
  return `${where}. ${severityLead(note.severity)} ${finish(note.message ?? "")}`;
}

function settle(sentence: string, status: string): string {
  if (status === "accepted") {
    return `${sentence} Accepted.`;
  }
  if (status === "rejected") {
    return `${sentence} Rejected.`;
  }
  return sentence;
}

export function proposalSentence(record: ProposalShape, names: DocNames): string {
  const place = placeFor(record, names);
  if (record.status === "stale") {
    return `${place} changed on disk. Reject this proposal.`;
  }
  if (record.kind === "structure") {
    const change = record.summary?.trim() || "A structure change";
    return settle(finish(change), record.status);
  }
  if (record.kind === "finding") {
    const first = record.findings?.[0];
    if (first) {
      return settle(
        findingSentence(
          {
            ...first,
            path: first.compendiumId ? null : record.files[0]?.path,
          },
          names,
        ),
        record.status,
      );
    }
  }
  const change = record.summary?.trim() || "A change";
  return settle(`${change} in ${place}.`, record.status);
}

export function readsSentence(name: string | null | undefined): string {
  const trimmed = name?.trim();
  if (!trimmed) {
    return "Open a scene or an entry for this to read.";
  }
  return `This reads ${trimmed}.`;
}

export function toolSentence(name: string | null | undefined, phase: "start" | "ok" | "fail"): string {
  const tool = name?.trim() || "a tool";
  if (phase === "start") {
    return `Using ${tool}.`;
  }
  if (phase === "fail") {
    return `${tool} failed.`;
  }
  return `${tool} finished.`;
}

export function jobBegan(label: string): string {
  const name = label.trim() || "The job";
  return `${name} is reading.`;
}

export function jobFinished(label: string): string {
  const name = label.trim() || "The job";
  return `${name} finished.`;
}
