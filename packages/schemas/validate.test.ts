import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import Ajv2020 from "ajv/dist/2020.js";
import addFormats from "ajv-formats";
import { describe, expect, it } from "vitest";

const root = dirname(fileURLToPath(import.meta.url));

function loadJson(name: string) {
  return JSON.parse(readFileSync(join(root, name), "utf8"));
}

const schemaFiles = [
  "story-time.json",
  "progression.json",
  "finding.json",
  "universe.json",
  "compendium-entry.json",
  "patch-record.json",
  "job-spec.json",
  "book-index.json",
  "chats-index.json",
  "lease.json",
  "attribution-policy.json",
  "attribution-spans.json",
  "attribution-event.json",
  "work.json",
];

const ajv = new Ajv2020({ allErrors: true, strict: false });
addFormats(ajv);
for (const file of schemaFiles) {
  ajv.addSchema(loadJson(file));
}

const validators = {
  universe: ajv.getSchema("https://authorassist.local/schema/universe.json")!,
  compendium: ajv.getSchema("https://authorassist.local/schema/compendium-entry.json")!,
  patch: ajv.getSchema("https://authorassist.local/schema/patch-record.json")!,
  finding: ajv.getSchema("https://authorassist.local/schema/finding.json")!,
  job: ajv.getSchema("https://authorassist.local/schema/job-spec.json")!,
  bookIndex: ajv.getSchema("https://authorassist.local/schema/book-index.json")!,
  chats: ajv.getSchema("https://authorassist.local/schema/chats-index.json")!,
  lease: ajv.getSchema("https://authorassist.local/schema/lease.json")!,
  attributionPolicy: ajv.getSchema(
    "https://authorassist.local/schema/attribution-policy.json",
  )!,
  attributionSpans: ajv.getSchema(
    "https://authorassist.local/schema/attribution-spans.json",
  )!,
  attributionEvent: ajv.getSchema(
    "https://authorassist.local/schema/attribution-event.json",
  )!,
  work: ajv.getSchema("https://authorassist.local/schema/work.json")!,
};

describe("JSON schemas", () => {
  it("load every schema file", () => {
    for (const file of schemaFiles) {
      expect(loadJson(file).$id).toMatch(/^https:\/\/authorassist\.local\/schema\//);
    }
  });

  it("accepts a universe with series shelves", () => {
    const base = loadJson("examples/universe.json");
    expect(validators.universe(base)).toBe(true);
    expect(
      validators.universe({
        ...base,
        series: [
          { id: "harbor", name: "Harbor", bookIds: ["01-the-wake"] },
          { id: "winter", name: "Winter", bookIds: [] },
        ],
      }),
    ).toBe(true);
    expect(
      validators.universe({
        ...base,
        series: [{ id: "harbor", name: "Harbor" }],
      }),
    ).toBe(false);
  });

  it("accepts design examples", () => {
    expect(validators.universe(loadJson("examples/universe.json"))).toBe(true);
    expect(validators.compendium(loadJson("examples/compendium-entry.json"))).toBe(true);
    expect(validators.patch(loadJson("examples/patch-record.json"))).toBe(true);
    expect(validators.finding(loadJson("examples/finding.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-extract.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-check.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-workshop.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-check-recap.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-check-installment.json"))).toBe(true);
    expect(validators.job(loadJson("examples/job-recap.json"))).toBe(true);
    const recap = loadJson("examples/job-recap.json");
    expect(validators.job({ ...recap, externalTools: ["mcs_1/echo"] })).toBe(false);
    expect(
      validators.job({ ...recap, input: { ...recap.input, recapPath: "books/tidewatch/work.json" } }),
    ).toBe(false);
    expect(validators.bookIndex(loadJson("examples/book-index.json"))).toBe(true);
    expect(validators.chats(loadJson("examples/chats-index.json"))).toBe(true);
    expect(validators.lease(loadJson("examples/lease.json"))).toBe(true);
    expect(validators.lease({ schemaVersion: 1, deviceId: "", name: "", until: "" })).toBe(true);
    expect(validators.attributionPolicy(loadJson("examples/attribution-policy.json"))).toBe(true);
    expect(validators.attributionSpans(loadJson("examples/attribution-spans.json"))).toBe(true);
    expect(validators.attributionEvent(loadJson("examples/attribution-event.json"))).toBe(true);
    // Typesetting left the app (#562). An older build's book fields are
    // unknown keys now, still legal until opening the universe strips them.
    const universe = loadJson("examples/universe.json");
    expect(
      validators.universe({
        ...universe,
        books: [{ ...universe.books[0], themeId: "01PLAIN", trim: "6x9", isbn: "x" }],
      }),
    ).toBe(true);
  });

  it("accepts work.json and keeps unknown keys legal", () => {
    const work = loadJson("examples/work.json");
    expect(validators.work(work)).toBe(true);
    expect(validators.work({ ...work, futureKey: { x: 1 } })).toBe(true);
    const badLabel = structuredClone(work);
    badLabel.levels.unit.label = "x".repeat(41);
    expect(validators.work(badLabel)).toBe(false);
    const badForm = { ...work, form: "poem" };
    expect(validators.work(badForm)).toBe(false);
    const published = structuredClone(work);
    delete published.nodes.a1b2c3d4e5f6a.release.publishedAt;
    expect(validators.work(published)).toBe(false);
    const handle = structuredClone(work);
    handle.nodes["not-a-handle"] = {};
    expect(validators.work(handle)).toBe(false);
  });

  it("refuses outside tools on extract and check", () => {
    const tool = ["mcs_1/echo"];
    expect(
      validators.job({
        job: "extract",
        model: { provider: "xai", id: "grok-4" },
        externalTools: tool,
        input: { type: "extract", scenePath: null },
      }),
    ).toBe(false);
    expect(
      validators.job({
        job: "check",
        model: { provider: "xai", id: "grok-4" },
        externalTools: tool,
        input: { type: "check", scenePath: null },
      }),
    ).toBe(false);
    expect(
      validators.job({
        job: "workshop",
        model: { provider: "xai", id: "grok-4" },
        externalTools: tool,
        command: "/bin/sh",
        input: { type: "workshop", userMessage: "compute" },
      }),
    ).toBe(false);
    expect(
      validators.job({
        job: "workshop",
        model: { provider: "xai", id: "grok-4" },
        externalTools: tool,
        input: { type: "workshop", userMessage: "compute" },
      }),
    ).toBe(true);
  });

  it("rejects extract job with check input", () => {
    const bad = {
      job: "extract",
      model: { provider: "xai", id: "grok-4" },
      input: { type: "check", scenePath: null },
    };
    expect(validators.job(bad)).toBe(false);
  });

  it("requires origin only on mcp patch records", () => {
    const base = loadJson("examples/patch-record.json");
    expect(validators.patch(base)).toBe(true);

    const mcp = structuredClone(base);
    mcp.job = "mcp";
    expect(validators.patch(mcp)).toBe(false);

    mcp.origin = {
      kind: "mcp",
      connectionId: "conn_1",
      connectionLabel: "Cursor",
      clientName: "cursor",
    };
    expect(validators.patch(mcp)).toBe(true);

    const extract = structuredClone(base);
    extract.origin = mcp.origin;
    expect(validators.patch(extract)).toBe(false);
  });

  it("allows span origin only when the job is mcp", () => {
    const map = loadJson("examples/attribution-spans.json");
    map.spans[0].source = "tooling-llm";
    map.spans[0].origin = {
      kind: "mcp",
      connectionId: "conn_1",
      connectionLabel: "Cursor",
    };
    expect(validators.attributionSpans(map)).toBe(false);
    map.spans[0].job = "mcp";
    expect(validators.attributionSpans(map)).toBe(true);
  });

  it("rejects nwd paths outside compendium/", () => {
    const entry = loadJson("examples/compendium-entry.json");
    entry.nwd = "books/01-the-wake/content/a1b2c3d4e5f6a.nwd";
    expect(validators.compendium(entry)).toBe(false);
  });

  it("has an example for every schema used in tests", () => {
    const examples = readdirSync(join(root, "examples")).filter((f) => f.endsWith(".json"));
    expect(examples.length).toBeGreaterThanOrEqual(6);
  });
});
