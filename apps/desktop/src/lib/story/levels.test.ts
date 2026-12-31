import { describe, expect, it } from "vitest";
import type { AgentLevel } from "../ipc.gen";
import { levelOptions, lowered, switchOffText } from "./levels";

const ALL: AgentLevel[] = ["off", "read", "propose", "act"];

describe("message permission switch", () => {
  it("lowers the setting and never raises it", () => {
    for (const setting of ALL) {
      expect(lowered(setting, null)).toBe(setting);
      for (const choice of ALL) {
        expect(ALL.indexOf(lowered(setting, choice))).toBe(Math.min(ALL.indexOf(setting), ALL.indexOf(choice)));
      }
    }
  });

  it("lists only levels the setting allows and the area has", () => {
    const values = (area: "Compendium" | "Planning", setting: AgentLevel) =>
      levelOptions(area, setting).map((o) => o.value);
    expect(values("Compendium", "propose")).toEqual(["read", "propose"]);
    expect(values("Compendium", "act")).toEqual(["read", "propose", "act"]);
    expect(values("Planning", "propose")).toEqual(["read", "propose"]);
    expect(values("Planning", "act")).toEqual(["read", "propose", "act"]);
  });

  it("explains itself when there is nothing to choose", () => {
    for (const setting of ALL) {
      for (const area of ["Compendium", "Planning"] as const) {
        expect(switchOffText(area, setting) === null).toBe(setting === "propose" || setting === "act");
      }
    }
    expect(switchOffText("Planning", "off")).not.toBe(switchOffText("Planning", "read"));
  });
});
