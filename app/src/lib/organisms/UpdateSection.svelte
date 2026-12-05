<script lang="ts">
  import { onDestroy } from "svelte";
  import Button from "../atoms/Button.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import { api, type UpdateStatus } from "../api/client";
  import { t } from "../i18n/index.svelte";

  let { autoUpdate = $bindable() }: { autoUpdate: boolean } = $props();

  let status = $state<UpdateStatus | null>(null);
  let busy = $state(false);

  void api
    .updateStatus()
    .then((next) => (status = next))
    .catch(() => undefined);
  const unlisten = api.onUpdate((next) => (status = next)).catch(() => undefined);
  onDestroy(() => void unlisten.then((stop) => stop?.()));

  async function check(): Promise<void> {
    busy = true;
    try {
      status = await api.checkUpdate();
    } catch (error) {
      if (status) status = { ...status, phase: "failed", message: String(error) };
    } finally {
      busy = false;
    }
  }

  async function install(): Promise<void> {
    try {
      await api.installUpdate();
    } catch (error) {
      if (status) status = { ...status, phase: "failed", message: String(error) };
    }
  }

  const message = $derived.by(() => {
    if (!status) return "";
    switch (status.phase) {
      case "checking":
        return t("settings.updates.checking");
      case "upToDate":
        return t("settings.updates.upToDate");
      case "available":
        return t("settings.updates.available", { version: status.version });
      case "installing": {
        const percent = status.total
          ? `${Math.min(100, Math.round((status.received / status.total) * 100))}%`
          : "";
        return t("settings.updates.installing", { version: status.version, percent });
      }
      case "failed":
        return t("settings.updates.failed", { message: status.message });
      default:
        return "";
    }
  });
</script>

<section>
  <h2>{t("settings.updates")}</h2>
  {#if status && !status.supported}
    <p class="note">{t("settings.updates.unsupported")}</p>
  {:else}
    <Toggle bind:checked={autoUpdate} label={t("settings.updates.auto")} />
    <p class="note">{t("settings.updates.note")}</p>
  {/if}
  <div class="row">
    {#if status}<span class="version">
        {t("settings.updates.current", { version: status.current })}
      </span>{/if}
    {#if status?.supported}
      {#if status.phase === "available"}
        <Button
          variant="primary"
          icon="download"
          label={t("settings.updates.install")}
          onclick={install}
        />
      {:else}
        <Button
          icon="restart"
          label={t("settings.updates.check")}
          disabled={busy || status.phase === "checking" || status.phase === "installing"}
          onclick={check}
        />
      {/if}
    {/if}
  </div>
  {#if message}<p class:error={status?.phase === "failed"} class="status">{message}</p>{/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
  .version {
    color: var(--color-text-subtle);
    font-size: var(--text-sm);
  }
  .note,
  .status {
    margin: 0;
    color: var(--color-text-subtle);
    font-size: var(--text-sm);
  }
  .status.error {
    color: var(--color-danger);
  }
</style>
