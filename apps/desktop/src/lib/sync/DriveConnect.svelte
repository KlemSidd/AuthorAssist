<script lang="ts">
  /**
   * Google Drive sign-in. Settings → Backup and "Open existing universe" both
   * use it, so none of it may need an open universe. The token stays in Rust.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import { driveConnect, formatInvokeError, type DriveStatus, type InvokeError } from "../ipc";

  let {
    status,
    busy = $bindable(false),
    onStart,
    onConnected,
    onError,
  }: {
    status: DriveStatus | null;
    busy?: boolean;
    onStart?: () => void;
    onConnected: (status: DriveStatus) => void;
    onError: (err: InvokeError) => void;
  } = $props();

  async function connect() {
    busy = true;
    onStart?.();
    try {
      onConnected(await driveConnect());
    } catch (e) {
      onError(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }
</script>

<div class="aa-actions">
  <Button class="primary" disabled={busy || !status?.pkceAvailable} onclick={() => void connect()}>
    Connect Google Drive
  </Button>
</div>
