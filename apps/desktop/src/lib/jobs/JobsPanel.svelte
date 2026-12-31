<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Button } from "@ui-sdk/svelte/button";
  import { Toolbar, ToolbarButton } from "@ui-sdk/svelte/toolbar";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";
  import { flags } from "../flags.svelte";
  import {
    findingSentence,
    jobBegan,
    jobFinished,
    proposalSentence,
    toolSentence,
    type DocNames,
  } from "../patches/decisions";
  import {
    chatsListImported,
    formatInvokeError,
    jobAbort,
    jobStart,
    jobStatus,
    settingsProviderStatus,
    type DirtyFile,
    type ImportedChat,
    type InvokeError,
    type JobEvent,
    type JobSpec,
    type ProviderStatus,
  } from "../ipc";

  let {
    impactCompendiumIds = $bindable<string[]>([]),
    docNames = { byPath: {}, byEntry: {} },
    chats = $bindable<ImportedChat[]>([]),
    busy = $bindable(false),
    heardModel = $bindable(false),
    jobLabel = $bindable("Job"),
    message = $bindable(""),
    syncing = $bindable(false),
    shown = false,
    onError,
    onFrozen,
    onEnded,
    onPatch,
    flushEditors,
    openSettings,
    onStarted,
  }: {
    impactCompendiumIds?: string[];
    docNames?: DocNames;
    chats?: ImportedChat[];
    busy?: boolean;
    heardModel?: boolean;
    jobLabel?: string;
    message?: string;
    syncing?: boolean;
    /** True while the Activity tab is on screen, so the wait line is not duplicated. */
    shown?: boolean;
    onError?: (err: InvokeError) => void;
    onFrozen?: (paths: string[]) => void;
    onEnded?: () => void;
    /** `queued` when a run just enqueued it, rather than the writer opening it. */
    onPatch?: (id?: string, queued?: boolean) => void;
    flushEditors?: () => Promise<DirtyFile[]>;
    openSettings?: () => void;
    /** A job started, so the Assistant can show its Activity tab. */
    onStarted?: () => void;
  } = $props();

  type JobRow = {
    key: string;
    patchId: string;
    kind: "patch" | "finding";
    severity: string;
    summary: string;
    paths: string[];
    compendiumId: string;
    line: number | null;
  };

  let log = $state("");
  let rows = $state<JobRow[]>([]);
  let jobId = $state<string | null>(null);
  let status = $state<ProviderStatus | null>(null);
  let unlisten: UnlistenFn | undefined;

  async function refresh() {
    try {
      status = await settingsProviderStatus();
      chats = await chatsListImported();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  function append(line: string) {
    log = log ? `${log}\n${line}` : line;
  }

  async function run(spec: JobSpec, label: string): Promise<boolean> {
    if (!flags.jobsEnabled) {
      return false;
    }
    if (!status?.hasKey) {
      message = "Add a key in Settings.";
      openSettings?.();
      return false;
    }
    busy = true;
    heardModel = false;
    message = "";
    log = "";
    rows = [];
    jobLabel = label;
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const result = await jobStart(spec, dirty);
      jobId = result.id;
      onFrozen?.(result.frozen);
      append(jobBegan(label));
      onStarted?.();
      return true;
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "no-api-key") {
        message = err.message;
        openSettings?.();
      } else if (err.code === "sync-running") {
        syncing = true;
        message = err.message;
      } else {
        onError?.(err);
      }
      busy = false;
      return false;
    }
  }

  export async function extractScene(scenePath: string | null, transcriptPath: string | null = null) {
    const scene = scenePath || null;
    const transcript = transcriptPath || null;
    if (!scene && !transcript) {
      message = "Open a scene or pick an imported chat.";
      return;
    }
    if (!status?.hasKey) {
      message = "Add a key in Settings.";
      openSettings?.();
      return;
    }
    await run(
      {
        job: "extract",
        model: { provider: status.provider, id: status.modelId },
        explicitCompendiumIds: [],
        input: { type: "extract", scenePath: scene, transcriptPath: transcript },
      },
      "Extract",
    );
  }

  /** The narrow Recap job: drafts only the body of one recap document. */
  export async function draftRecap(recapPath: string, bookId: string, forEpisode: string) {
    if (!status?.hasKey) {
      message = "Add a key in Settings.";
      openSettings?.();
      return;
    }
    await run(
      {
        job: "recap",
        model: { provider: status.provider, id: status.modelId },
        input: { type: "recap", bookId, recapPath, forEpisode },
      },
      "Recap",
    );
  }

  export async function checkScene(
    scenePath: string | null,
    scope: "scene" | "impact" | "recap" | "installment" | "plan" | "plan-vs-draft" = "scene",
  ) {
    if (scope !== "impact" && !scenePath) {
      message = "Open a scene to Check.";
      return;
    }
    if (!status?.hasKey) {
      message = "Add a key in Settings.";
      openSettings?.();
      return;
    }
    const ids = scope === "impact" ? [...impactCompendiumIds] : [];
    const started = await run(
      {
        job: "check",
        model: { provider: status.provider, id: status.modelId },
        explicitCompendiumIds: ids,
        input: {
          type: "check",
          scenePath: scope === "impact" ? null : scenePath,
          filter: {
            scope,
            ...(ids.length ? { compendiumIds: ids } : {}),
          },
        },
      },
      scope === "impact"
        ? "Impact Check"
        : scope === "recap"
          ? "Recap Check"
          : scope === "installment"
            ? "Installment Check"
            : scope === "plan"
              ? "Plan Check"
              : scope === "plan-vs-draft"
                ? "Draft vs plan"
                : "Check",
    );
    if (scope === "impact" && started) {
      impactCompendiumIds = [];
    }
  }

  export async function abortJob() {
    try {
      await jobAbort();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  onMount(() => {
    void refresh();
    void jobStatus()
      .then((s) => {
        syncing = Boolean(s.syncing);
      })
      .catch(() => {
        /* ignore */
      });
    void listen<string>("run:kind", (ev) => {
      syncing = ev.payload === "sync";
      if (syncing) {
        message = "Sync is running.";
      } else if (message === "Sync is running.") {
        message = "";
      }
    }).then((fn) => {
      const prev = unlisten;
      unlisten = () => {
        prev?.();
        fn();
      };
    });
    void listen<JobEvent>("job:event", (ev) => {
      const p = ev.payload;
      if (jobId && p.jobId && p.jobId !== jobId) {
        return;
      }
      if (p.type === "text_delta" && p.delta) {
        heardModel = true;
        log += p.delta;
      } else if (p.type === "tool_start") {
        heardModel = true;
        append(toolSentence(p.toolName, "start"));
      } else if (p.type === "tool_end") {
        append(toolSentence(p.toolName, p.isError ? "fail" : "ok"));
      } else if (p.type === "patch_enqueued") {
        const patchId = p.patchId ?? "";
        const next: JobRow[] = [
          {
            key: `${patchId}:patch`,
            patchId,
            kind: "patch",
            severity: "",
            summary: p.summary?.trim() || "A change",
            paths: p.paths ?? [],
            compendiumId: "",
            line: null,
          },
        ];
        for (const finding of p.findings ?? []) {
          next.push({
            key: `${patchId}:finding:${finding.id ?? next.length}`,
            patchId,
            kind: "finding",
            severity: finding.severity ?? "info",
            summary: finding.message ?? "",
            paths: p.paths ?? [],
            compendiumId: finding.compendiumId ?? "",
            line: finding.span?.line ?? null,
          });
        }
        rows = [...rows, ...next];
        onPatch?.(patchId, true);
      } else if (p.type === "warning") {
        append(p.message?.trim() || "A warning.");
      } else if (p.type === "error") {
        append(p.message?.trim() || "The job failed.");
      } else if (p.type === "job_end") {
        append(jobFinished(jobLabel));
        busy = false;
        jobId = null;
        onFrozen?.([]);
        onEnded?.();
      }
    }).then((fn) => {
      unlisten = fn;
    });
    void listen("job:ended", () => {
      busy = false;
      jobId = null;
      onFrozen?.([]);
      onEnded?.();
    }).then((fn) => {
      const prev = unlisten;
      unlisten = () => {
        prev?.();
        fn();
      };
    });
  });

  function rowSentence(row: JobRow): string {
    if (row.kind === "finding") {
      return findingSentence(
        {
          severity: row.severity,
          message: row.summary,
          compendiumId: row.compendiumId || null,
          line: row.line,
          path: row.compendiumId ? null : row.paths[0],
        },
        docNames,
      );
    }
    return proposalSentence(
      {
        kind: "manuscript",
        status: "pending",
        summary: row.summary,
        files: row.paths.map((path) => ({ path })),
      },
      docNames,
    );
  }

  onDestroy(() => {
    unlisten?.();
  });
</script>

{#if flags.jobsEnabled}
  <section class="jobs">
    {#if !status?.hasKey}
      <p class="warn">
        Add a key in Settings.
        <Button onclick={() => openSettings?.()}>Settings</Button>
      </p>
    {/if}
    {#if !busy && !message && rows.length === 0 && !log.trim()}
      <p class="meta" data-testid="activity-empty">
        Extract, Check, and Recap runs show here. Start one from the Tools menu or a right-click.
      </p>
    {/if}
    {#if shown && busy && !heardModel}
      <p class="meta" data-testid="job-wait">
        Working. The model can stay quiet for several minutes while it reads the prompt.
      </p>
    {/if}

    {#if message}
      <p class="msg">{message}</p>
    {/if}
    {#if rows.length > 0}
      <ul class="rows">
        <Toolbar orientation="vertical" aria-label="Job results">
          {#each rows as row (row.key)}
            <li>
              <ToolbarButton
                class="decision"
                data-testid={row.kind === "patch" ? "job-patch-row" : "job-finding-row"}
                onclick={() => onPatch?.(row.patchId)}
              >
                {rowSentence(row)}
              </ToolbarButton>
            </li>
          {/each}
        </Toolbar>
      </ul>
    {/if}
    {#if log.trim()}
      <Collapsible class="stream" data-testid="job-stream">
        <CollapsibleTrigger class="aa-disclosure">Read the reply</CollapsibleTrigger>
        <CollapsiblePanel>
          <p class="reply">{log}</p>
        </CollapsiblePanel>
      </Collapsible>
    {/if}
  </section>
{:else}
  <p class="meta">Jobs are turned off in Settings.</p>
{/if}

<style>
  .jobs {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    text-align: left;
  }

  .meta,
  .msg {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .warn {
    margin: 0;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .msg {
    color: var(--aa-faint);
  }

  .rows {
    list-style: none;
    margin: var(--aa-space-2) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  .rows :global([role="toolbar"]) {
    display: contents;
  }

  .rows :global(button.decision) {
    width: 100%;
    text-align: left;
    padding: 0;
    font-size: var(--aa-text-md);
    line-height: 1.45;
    color: var(--aa-ink);
    background: transparent;
  }

  .rows :global(button.decision:hover:not(:disabled)) {
    background: transparent;
    text-decoration: underline;
    text-underline-offset: 0.15em;
  }

  * :global(.stream) {
    margin-top: var(--aa-space-2);
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .reply {
    margin: var(--aa-space-2) 0 0;
    max-height: 8rem;
    overflow: auto;
    font: inherit;
    font-size: var(--aa-text-sm);
    line-height: 1.5;
    color: var(--aa-muted);
    white-space: pre-wrap;
  }
</style>
