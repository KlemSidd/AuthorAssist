import { describe, expect, it } from "vitest";
import type { AgentGrantsView, GrantStore, SurfaceGrants } from "../ipc.gen";
import { allToRead, cell, connectionSummary, effective, EVERY, savedAt, universeRows, withLevel, type Scope } from "./grants";

const ONE: Scope = { kind: "universe", universe: "u1" };
const WAKE: Scope = { kind: "work", universe: "u1", work: "wake" };

function side(grants: Partial<GrantStore> = {}): SurfaceGrants {
  return {
    grants: { application: {}, universes: {}, books: {}, ...grants },
    offered: { Jobs: ["off", "read", "propose", "act"], Library: ["read"], Compendium: ["read", "propose"] },
    defaults: { Jobs: "read", Library: "read", Compendium: "propose" },
    universeOnly: [],
    problem: null,
  };
}

describe("agent permissions", () => {
  it("resolves a work, then its universe, then every universe, then the default", () => {
    const at = side({
      application: { Jobs: "act" },
      universes: { u1: { Jobs: "propose" } },
      books: { "u1/wake": { Jobs: "off" } },
    });
    expect(effective(at, WAKE, "Jobs")).toBe("off");
    expect(effective(at, { ...WAKE, work: "other" }, "Jobs")).toBe("propose");
    expect(effective(at, { kind: "universe", universe: "u2" }, "Jobs")).toBe("act");
    expect(effective(at, EVERY, "Compendium")).toBe("propose");
  });

  it("removes a scope whose last level is cleared, and changes nothing else", () => {
    const start = side({ application: { Jobs: "off" }, universes: { u1: { Jobs: "act" } } }).grants;
    expect(withLevel(start, ONE, "Jobs", null)).toEqual({ application: { Jobs: "off" }, universes: {}, books: {} });
    expect(withLevel(start, WAKE, "Jobs", "read").universes).toBe(start.universes);
    expect(start.universes).toEqual({ u1: { Jobs: "act" } });
  });

  it("never raises an area with Set all to Read, at any scope", () => {
    for (const scope of [EVERY, ONE, WAKE]) {
      for (const jobs of ["off", "read", "propose", "act"] as const) {
        const before = side({ application: { Jobs: jobs, Library: "off", Compendium: "off" } });
        const store = allToRead(before, scope);
        expect(store !== null).toBe(jobs === "propose" || jobs === "act");
        if (!store) continue;
        const after = { ...before, grants: store };
        expect(effective(after, scope, "Jobs")).toBe("read");
        expect(effective(after, scope, "Library")).toBe("off");
        expect(effective(after, scope, "Compendium")).toBe("off");
        // A later change above does not raise it.
        if (scope.kind !== "every") expect(savedAt(store, scope)).toEqual({ Jobs: "read" });
      }
    }
  });

  it("shows text where there is nothing to choose, and a way back from Off", () => {
    expect(cell(side(), EVERY, "Library")).toEqual({ kind: "fixed", level: "read" });
    expect(cell(side(), ONE, "Library")).toEqual({ kind: "fixed", level: "read" });
    expect(cell(side(), EVERY, "Remotes")).toEqual({ kind: "none" });
    // Nothing checks an area with one level, so a damaged file does not show it as Off.
    expect(cell(side({ application: { Library: "off" } }), EVERY, "Library")).toEqual({ kind: "fixed", level: "read" });
    const damaged = cell({ ...side({ application: { Compendium: "off" } }), offered: { Compendium: ["read", "propose"] } }, EVERY, "Compendium");
    expect(damaged).toMatchObject({ kind: "choice", value: "off", damaged: true });
    expect(damaged.kind === "choice" && damaged.options.map((o) => o.value)).toEqual(["off", "read", "propose"]);
  });

  it("offers no level for one work where only the universe's counts", () => {
    const jobs = { ...side({ universes: { u1: { Jobs: "act" } } }), universeOnly: ["Jobs"] };
    expect(cell(jobs, WAKE, "Jobs")).toEqual({ kind: "universe", level: "act" });
    expect(cell(jobs, ONE, "Jobs")).toMatchObject({ kind: "choice", value: "act" });
    // Set all to Read does not save one that would do nothing.
    expect(allToRead({ ...jobs, offered: { Jobs: ["off", "read", "act"] } }, WAKE)).toBe(null);
    // One saved before can still be seen and cleared.
    const old = { ...side({ books: { "u1/wake": { Jobs: "off" } } }), universeOnly: ["Jobs"] };
    expect(cell(old, WAKE, "Jobs")).toMatchObject({ kind: "choice", value: "off" });
  });

  it("lists scopes that are gone, and keeps the open universe first", () => {
    const view: AgentGrantsView = {
      areas: ["Jobs"],
      panel: side({ books: { "u1/lost": { Jobs: "act" } } }),
      mcp: side({ universes: { gone: { Jobs: "act" } } }),
    };
    const rows = universeRows(view, [{ id: "u2", name: "Two", openedAt: "", shelves: [] }], { id: "u1", name: "One", works: [] });
    expect(rows.map((row) => row.id)).toEqual(["u1", "u2", "gone"]);
    expect(rows[0]?.works.map((work) => work.id)).toEqual(["lost"]);
  });

  it("sums up what connections may do", () => {
    const say = (grants: Partial<GrantStore>) =>
      connectionSummary({ areas: ["Library", "Compendium", "Jobs"], panel: side(), mcp: side(grants) });
    expect(say({ application: { Compendium: "read" } })).toBe("Connections can read every area and change nothing.");
    expect(say({ application: { Jobs: "act" }, universes: { u1: { Jobs: "off" } } })).toBe(
      "Connections can act in Jobs, propose changes in Compendium, and only read Library. One universe or work has its own settings.",
    );
    expect(say({ application: { Jobs: "off", Library: "off", Compendium: "off" } })).toBe(
      "Connections can do nothing now. Every area is Off.",
    );
  });
});
