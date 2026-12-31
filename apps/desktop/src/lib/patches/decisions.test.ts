import { describe, expect, it } from "vitest";
import {
  findingSentence,
  jobBegan,
  proposalSentence,
  readsSentence,
  toolSentence,
  type DocNames,
} from "./decisions";

const names: DocNames = {
  byPath: {
    "books/the-wake/content/ccccccccccccc.nwd": "Harbor night",
    "compendium/characters/mara.nwd": "Mara",
  },
  byEntry: { mara: "Mara" },
};

describe("proposal sentences", () => {
  it("names the scene and the change, and leaves the path out", () => {
    const sentence = proposalSentence(
      {
        kind: "manuscript",
        status: "pending",
        summary: "Add lantern",
        files: [{ path: "books/the-wake/content/ccccccccccccc.nwd" }],
      },
      names,
    );
    expect(sentence).toBe("Add lantern in Harbor night.");
    expect(sentence).not.toContain("books/");
  });

  it("falls back to a document phrase when the name is unknown", () => {
    const sentence = proposalSentence(
      {
        kind: "manuscript",
        status: "pending",
        summary: "Add lantern",
        files: [{ path: "books/the-wake/content/unknown.nwd" }],
      },
      names,
    );
    expect(sentence).toBe("Add lantern in this scene.");
    expect(sentence).not.toContain("unknown.nwd");
  });

  it("names Reject as the next step for a stale proposal", () => {
    expect(
      proposalSentence(
        {
          kind: "manuscript",
          status: "stale",
          summary: "Add lantern",
          files: [{ path: "books/the-wake/content/ccccccccccccc.nwd" }],
        },
        names,
      ),
    ).toBe("Harbor night changed on disk. Reject this proposal.");
  });

  it("states a structure change without a scene", () => {
    expect(
      proposalSentence(
        {
          kind: "structure",
          status: "pending",
          summary: "Add The Harbor",
          files: [],
        },
        names,
      ),
    ).toBe("Add The Harbor.");
    expect(
      proposalSentence(
        { kind: "structure", status: "pending", summary: "  ", files: [] },
        names,
      ),
    ).toBe("A structure change.");
  });

  it("reads a finding as the passage, then the note", () => {
    expect(
      findingSentence(
        { severity: "warning", message: "Day length changed", compendiumId: "mara" },
        { byPath: {}, byEntry: {} },
      ),
    ).toBe("mara. A warning: Day length changed.");
    expect(
      findingSentence(
        { severity: "warning", message: "Day length changed", compendiumId: "mara", line: 4 },
        names,
      ),
    ).toBe("Mara, line 4. A warning: Day length changed.");
  });

  it("names what Workshop will read", () => {
    expect(readsSentence("Harbor night")).toBe("This reads Harbor night.");
    expect(readsSentence("  ")).toBe("Open a scene or an entry for this to read.");
  });

  it("turns tool events into sentences without a job id", () => {
    expect(jobBegan("Extract")).toBe("Extract is reading.");
    expect(toolSentence("calculator", "start")).toBe("Using calculator.");
    expect(toolSentence("calculator", "fail")).toBe("calculator failed.");
    expect(toolSentence("calculator", "ok")).toBe("calculator finished.");
  });
});
