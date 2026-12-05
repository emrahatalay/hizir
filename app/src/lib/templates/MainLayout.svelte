<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "../atoms/Icon.svelte";
  import { t, type MessageKey } from "../i18n/index.svelte";
  import QuotaMeter from "../molecules/QuotaMeter.svelte";
  import DownloadSidebar from "../organisms/DownloadSidebar.svelte";
  import { downloads } from "../stores/downloads.svelte";
  import { ui, type Page } from "../stores/ui.svelte";

  let { children }: { children: Snippet } = $props();

  const items: { page: Page; icon: IconName; label: MessageKey }[] = [
    { page: "downloads", icon: "download", label: "nav.downloads" },
    { page: "scheduler", icon: "clock", label: "nav.scheduler" },
    { page: "settings", icon: "settings", label: "nav.settings" },
  ];
</script>

<div class="layout">
  <nav class="sidebar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <span class="logo"><Icon name="bolt" size={16} /></span>
      <span>{t("appName")}</span>
    </div>
    {#each items as item (item.page)}
      <button class:active={ui.page === item.page} onclick={() => (ui.page = item.page)}>
        <Icon name={item.icon} />
        <span>{t(item.label)}</span>
        {#if item.page === "downloads" && downloads.activeCount > 0}
          <span class="count">{downloads.activeCount}</span>
        {/if}
      </button>
    {/each}
    <hr />
    <DownloadSidebar />
    <QuotaMeter />
  </nav>
  <main>{@render children()}</main>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 210px 1fr;
    height: 100%;
  }
  .sidebar {
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3) var(--space-2);
    border-right: 1px solid var(--color-border);
    background: var(--color-bg);
  }
  hr {
    flex: none;
    width: 100%;
    margin: var(--space-2) 0;
    border: 0;
    border-top: 1px solid var(--color-border);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 36px;
    padding: 0 var(--space-2);
    margin-bottom: var(--space-3);
    font-weight: var(--weight-semibold);
    font-size: var(--text-lg);
  }
  .logo {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    background: var(--color-accent);
    color: var(--color-on-accent);
  }
  nav > button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-muted);
    font-weight: var(--weight-medium);
    text-align: left;
    cursor: pointer;
  }
  nav > button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  nav > button.active {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .count {
    margin-left: auto;
    min-width: 18px;
    padding: 0 6px;
    border-radius: var(--radius-full);
    background: var(--color-accent);
    color: var(--color-on-accent);
    font-size: var(--text-xs);
    text-align: center;
  }
  main {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--color-bg);
  }
</style>
