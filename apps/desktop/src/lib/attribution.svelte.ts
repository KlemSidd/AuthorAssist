import { attributionPolicyGet, attributionPolicySet, type AttributionPolicy } from "./ipc";

export const attributionPolicy: AttributionPolicy = $state({
  schemaVersion: 1,
  universeId: "",
  disablePaste: false,
});

function apply(next: AttributionPolicy) {
  attributionPolicy.schemaVersion = next.schemaVersion;
  attributionPolicy.universeId = next.universeId;
  attributionPolicy.disablePaste = next.disablePaste;
  attributionPolicy.updatedAt = next.updatedAt;
}

export async function refreshAttributionPolicy() {
  apply(await attributionPolicyGet());
}

export async function saveDisablePaste(disablePaste: boolean) {
  apply(await attributionPolicySet(disablePaste));
}
