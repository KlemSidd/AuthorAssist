import type { AgentLevel } from "../ipc.gen";

/** The areas a message has a permission switch for (docs/agent-grants-design.md AG5). */
export type SwitchArea = "Compendium" | "Planning";

const RANK: Record<AgentLevel, number> = { off: 0, read: 1, propose: 2, act: 3 };

/** What each level lets this message do. A level with no label is not offered. */
const LABELS: Record<SwitchArea, Partial<Record<AgentLevel, string>>> = {
  Compendium: { read: "Talk only", propose: "Queue Compendium changes", act: "Apply Compendium changes" },
  Planning: { read: "Talk only", propose: "Queue plan changes", act: "Apply plan changes" },
};

/** The writer's choice for one message under the setting. It never raises the setting. */
export function lowered(setting: AgentLevel, choice: AgentLevel | null): AgentLevel {
  return choice && RANK[choice] < RANK[setting] ? choice : setting;
}

/** The levels the switch can take under the setting, lowest first. */
export function levelOptions(area: SwitchArea, setting: AgentLevel): { value: AgentLevel; label: string }[] {
  return (["read", "propose", "act"] as const).flatMap((value) => {
    const label = LABELS[area][value];
    return label && RANK[value] <= RANK[setting] ? [{ value, label }] : [];
  });
}

/** Why there is no switch, when the setting leaves nothing to choose. The Settings link follows. */
export function switchOffText(area: SwitchArea, setting: AgentLevel): string | null {
  if (levelOptions(area, setting).length > 1) return null;
  if (area === "Compendium") return "Compendium changes are off in";
  return setting === "off" ? "Planning is off in" : "Plan changes are off in";
}
