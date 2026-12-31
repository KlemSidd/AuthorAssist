import { settingsFlagsGet, settingsFlagsSet, type FeatureFlags } from "./ipc";

export const flags: FeatureFlags = $state({
  jobsEnabled: true,
  workshopEnabled: true,
  githubEasyButton: true,
  mcpServer: false,
  mcpClient: false,
  mcpServerHttp: false,
  mcpHttpPort: 8756,
  storyChatEnabled: true,
});

function apply(next: FeatureFlags) {
  flags.jobsEnabled = next.jobsEnabled;
  flags.workshopEnabled = next.workshopEnabled;
  flags.githubEasyButton = next.githubEasyButton;
  flags.mcpServer = next.mcpServer;
  flags.mcpClient = next.mcpClient;
  flags.mcpServerHttp = next.mcpServerHttp;
  flags.mcpHttpPort = next.mcpHttpPort;
  flags.storyChatEnabled = next.storyChatEnabled;
}

export async function refreshFlags() {
  apply(await settingsFlagsGet());
}

export async function saveFlags(next: FeatureFlags) {
  apply(await settingsFlagsSet(next));
}
