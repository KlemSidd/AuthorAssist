import { describe, expect, it } from "vitest";
import type { WorkMeta } from "../ipc";
import { NOVEL_LABELS, PRESETS, lengthCategory, levelLabel, levelUsed, presetInfo } from "./forms";

function serial(): WorkMeta {
  return {
    schemaVersion: 1,
    form: "serial",
    levels: {
      group: { label: "Season", use: true },
      title: { label: "Title page", use: true },
      unit: { label: "Episode", use: true, numbered: true },
      scene: { label: "Scene", use: true },
      section: { label: "Beat", use: false },
    },
    lengthScheme: "sfwa",
    nodes: {},
    members: [],
  };
}

describe("forms", () => {
  it("lists every preset once with a band", () => {
    const names = PRESETS.map((row) => row.preset);
    expect(new Set(names).size).toBe(names.length);
    expect(names).toContain("compiled-collection");
    for (const row of PRESETS) {
      expect(row.band.length).toBeGreaterThan(0);
    }
    expect(presetInfo("flash").band).toBe("Under 1,000 words");
  });

  it("keeps today's labels when there is no work.json", () => {
    expect(levelLabel(null, "unit")).toBe("Chapter");
    expect(levelLabel(undefined, "group")).toBe("Act");
    expect(levelUsed(null, "section")).toBe(true);
    expect(NOVEL_LABELS.scene).toBe("Scene");
  });

  it("uses the work's labels and use flags", () => {
    const work = serial();
    expect(levelLabel(work, "group")).toBe("Season");
    expect(levelLabel(work, "unit")).toBe("Episode");
    expect(levelUsed(work, "section")).toBe(false);
  });

  it("puts boundaries on the right side of each band", () => {
    const cases: [number, string][] = [
      [999, "flash"],
      [1000, "short-story"],
      [7499, "short-story"],
      [7500, "novelette"],
      [17499, "novelette"],
      [17500, "novella"],
      [39999, "novella"],
      [40000, "novel"],
    ];
    for (const [words, want] of cases) {
      expect(lengthCategory(words, "sfwa")).toBe(want);
    }
    expect(lengthCategory(1200, "flash-1500")).toBe("flash");
    expect(lengthCategory(1200, "flash-1000")).toBe("short-story");
    expect(lengthCategory(1200, "none")).toBeNull();
  });
});

import { levelOffered, levelTitle, levelWord, wordsWithTarget } from "./forms";

describe("level words", () => {
  const serialLevels = {
    group: { label: "Season", use: true },
    title: { label: "Title page", use: true },
    unit: { label: "Episode", use: true },
    scene: { label: "Scene", use: true },
    section: { label: "Beat", use: false },
  };

  it("reads exactly as today without work.json", () => {
    expect(`New ${levelWord(null, "unit")}`).toBe("New chapter");
    expect(`New ${levelWord(null, "group")}`).toBe("New act");
    expect(`New ${levelWord(null, "title")}`).toBe("New title page");
    expect(levelTitle(null, "group")).toBe("Act");
    expect(levelOffered(null, [], "section")).toBe(true);
  });

  it("uses the writer's labels as written", () => {
    expect(`New ${levelWord(serialLevels, "unit")}`).toBe("New Episode");
    expect(`New ${levelWord(serialLevels, "scene")}`).toBe("New scene");
    expect(levelTitle(serialLevels, "group")).toBe("Season");
    expect(levelOffered(serialLevels, [], "section")).toBe(false);
    expect(levelOffered(serialLevels, ["section"], "section")).toBe(true);
  });

  it("formats targets", () => {
    expect(wordsWithTarget(1234, null)).toBe("1,234 words");
    expect(wordsWithTarget(1234, 3500)).toBe("1,234 / 3,500 words");
  });
});
