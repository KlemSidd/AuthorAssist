<script lang="ts">
  /**
   * The S3 backup settings and keys. Settings → Backup and "Open existing
   * universe" both use it, so none of it may need an open universe. The keys go
   * one way: the window never gets them back.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import type { Snippet } from "svelte";
  import { formatInvokeError, s3Set, type InvokeError, type S3BackupStatus } from "../ipc";
  import { syncOutside } from "../shell/syncOutside.svelte";

  let {
    status,
    busy = $bindable(false),
    submitLabel = "Save",
    prefixPlaceholder = "authorassist/universe-id",
    onSaved,
    onError,
    actions,
  }: {
    status: S3BackupStatus | null;
    busy?: boolean;
    submitLabel?: string;
    prefixPlaceholder?: string;
    onSaved: (status: S3BackupStatus) => void;
    onError: (err: InvokeError) => void;
    /** Buttons before the submit button. */
    actions?: Snippet;
  } = $props();

  let endpoint = $state("");
  let bucket = $state("");
  let prefix = $state("");
  let region = $state("us-east-1");
  let access = $state("");
  let secret = $state("");

  // The saved settings arrive after the form is drawn.
  syncOutside(() => {
    if (!status) return;
    endpoint = status.endpoint;
    bucket = status.bucket;
    prefix = status.prefix;
    region = status.region || "us-east-1";
  });

  async function save() {
    busy = true;
    try {
      const next = await s3Set(
        {
          endpoint: endpoint.trim(),
          bucket: bucket.trim(),
          prefix: prefix.trim(),
          region: region.trim() || "us-east-1",
        },
        access.trim() || undefined,
        secret.trim() || undefined,
      );
      access = "";
      secret = "";
      onSaved(next);
    } catch (e) {
      onError(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }
</script>

<form
  class="aa-fields"
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  <label>
    Endpoint
    <Input
      bind:value={endpoint}
      placeholder="https://s3.us-east-1.amazonaws.com"
      disabled={busy}
      autocomplete="off"
    />
  </label>
  <label>
    Bucket
    <Input bind:value={bucket} disabled={busy} autocomplete="off" />
  </label>
  <label>
    Prefix (optional)
    <Input bind:value={prefix} placeholder={prefixPlaceholder} disabled={busy} autocomplete="off" />
  </label>
  <label>
    Region
    <Input bind:value={region} placeholder="us-east-1" disabled={busy} autocomplete="off" />
  </label>
  <label>
    Access key
    <Input
      bind:value={access}
      placeholder={status?.hasKeys ? "•••••••• (saved)" : ""}
      disabled={busy}
      autocomplete="off"
    />
  </label>
  <label>
    Secret
    <Input type="password" bind:value={secret} disabled={busy} autocomplete="off" />
  </label>
  <div class="aa-actions">
    {@render actions?.()}
    <Button type="submit" class="primary" disabled={busy}>{submitLabel}</Button>
  </div>
</form>
