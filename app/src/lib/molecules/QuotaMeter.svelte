<script lang="ts">
  // Hourly quota at the bottom of the sidebar: how much is used and when the hour ends.
  // Polls only while a quota is set.
  import { api } from "../api/client";
  import type { QuotaStatus } from "../api/bindings/QuotaStatus";
  import { formatBytes } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";
  import { settings } from "../stores/settings.svelte";

  let status = $state<QuotaStatus | null>(null);
  const enabled = $derived(Boolean(settings.value?.hourlyQuota));

  $effect(() => {
    if (!enabled) {
      status = null;
      return;
    }
    let stopped = false;
    const poll = async () => {
      const next = await api.quota().catch(() => null);
      if (!stopped) status = next;
    };
    void poll();
    const timer = setInterval(poll, 2000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  });

  const ratio = $derived(status?.limit ? Math.min(1, status.used / status.limit) : 0);
  const minutes = $derived(status?.resetsIn == null ? null : Math.ceil(status.resetsIn / 60));
</script>

{#if status?.limit}
  <div class="quota" class:full={status.exhausted} title={t("quota.hint")}>
    <div class="line">
      <span>{t("quota.title")}</span>
      <span class="numbers">
        {formatBytes(status.used, i18n.language)} / {formatBytes(status.limit, i18n.language)}
      </span>
    </div>
    <div class="track"><div class="fill" style:width="{ratio * 100}%"></div></div>
    {#if minutes !== null}
      <span class="note">
        {status.exhausted ? t("quota.full", { minutes }) : t("quota.resets", { minutes })}
      </span>
    {/if}
  </div>
{/if}

<style>
  .quota {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: auto;
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    font-size: var(--text-xs);
  }
  .line {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
    color: var(--color-text-muted);
  }
  .numbers {
    color: var(--color-text);
    font-variant-numeric: tabular-nums;
  }
  .track {
    height: 4px;
    border-radius: 2px;
    background: var(--color-track);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--color-accent);
  }
  .full .fill {
    background: var(--color-warning);
  }
  .note {
    color: var(--color-text-subtle);
  }
  .full .note {
    color: var(--color-warning);
  }
</style>
