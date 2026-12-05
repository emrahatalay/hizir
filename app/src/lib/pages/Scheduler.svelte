<script lang="ts">
  // IDM style scheduler: the queues on the left, the chosen one's settings on the right.
  // The main queue (id 0) lives in the top-level settings; extra queues in `queues`.
  // Changes are saved after a short pause.
  import Button from "../atoms/Button.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import QueueEditor, { type QueueDraft } from "../organisms/QueueEditor.svelte";
  import type { Settings } from "../api/bindings/Settings";
  import { t } from "../i18n/index.svelte";
  import { performOn } from "../stores/bulk";
  import { downloads } from "../stores/downloads.svelte";
  import { settings } from "../stores/settings.svelte";

  let selected = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: Settings | null = $state(null);

  /** What is shown: the pending edit if any, else the saved settings. */
  const current = $derived(pending ?? settings.value);
  const queues = $derived<QueueDraft[]>(
    current
      ? [
          {
            id: 0,
            name: t("queue.main"),
            maxConcurrent: current.maxConcurrent,
            window: current.queueWindow,
          },
          ...current.queues,
        ]
      : [],
  );
  const queue = $derived(queues.find((entry) => entry.id === selected) ?? queues[0]);
  const items = $derived(
    downloads.allItems.filter((item) => downloads.inSection(item, `queue:${selected}`)),
  );

  function save(next: Settings): void {
    pending = next;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const value = pending;
      if (!value) return;
      await settings.save(value);
      pending = null;
    }, 400);
  }

  function change(next: QueueDraft): void {
    if (!current) return;
    if (next.id === 0) {
      save({ ...current, maxConcurrent: next.maxConcurrent, queueWindow: next.window });
    } else {
      save({
        ...current,
        queues: current.queues.map((entry) => (entry.id === next.id ? { ...next } : entry)),
      });
    }
  }

  function add(): void {
    if (!current) return;
    const id = Math.max(0, ...current.queues.map((entry) => entry.id)) + 1;
    save({
      ...current,
      queues: [
        ...current.queues,
        { id, name: t("queue.newName", { number: id }), maxConcurrent: 2, window: null },
      ],
    });
    selected = id;
  }

  function remove(id: number): void {
    if (!current || id === 0) return;
    // Its downloads fall back to the main queue (the engine treats unknown queues so).
    save({ ...current, queues: current.queues.filter((entry) => entry.id !== id) });
    selected = 0;
  }
</script>

<div class="page">
  <header>
    <h1>{t("nav.scheduler")}</h1>
    <p>{t("scheduler.intro")}</p>
  </header>
  {#if current && queue}
    <div class="columns">
      <aside>
        <ul role="listbox" aria-label={t("section.queues")}>
          {#each queues as entry (entry.id)}
            <li>
              <button
                type="button"
                role="option"
                aria-selected={entry.id === selected}
                class:active={entry.id === selected}
                onclick={() => (selected = entry.id)}
              >
                <span class="name">{entry.name}</span>
                {#if entry.window}<span class="badge">{t("queue.scheduledBadge")}</span>{/if}
                <span class="count">{downloads.count(`queue:${entry.id}`)}</span>
              </button>
            </li>
          {/each}
        </ul>
        <Button icon="plus" label={t("queue.add")} onclick={add} />
      </aside>
      <section>
        <h2>{queue.name}</h2>
        <QueueEditor {queue} onchange={change} />
        <div class="actions">
          <Button
            icon="play"
            label={t("queue.startNow")}
            onclick={() => void performOn(items, "resume")}
          />
          <Button
            icon="pause"
            label={t("queue.stopNow")}
            onclick={() => void performOn(items, "pause")}
          />
          <span class="spacer"></span>
          {#if queue.id !== 0}
            <Button
              variant="danger"
              icon="trash"
              label={t("queue.remove")}
              onclick={() => remove(queue.id)}
            />
          {/if}
        </div>
        <p class="hint">{t("queue.manualHint", { count: items.length })}</p>
        <hr />
        <Toggle
          checked={current.shutdownWhenDone}
          label={t("settings.shutdown")}
          onchange={(checked) => current && save({ ...current, shutdownWhenDone: checked })}
        />
      </section>
    </div>
  {/if}
</div>

<style>
  .page {
    height: 100%;
    overflow-y: auto;
    padding: var(--space-5) var(--space-6, 32px);
  }
  header h1 {
    margin: 0;
    font-size: var(--text-xl, 20px);
  }
  header p {
    margin: var(--space-1) 0 var(--space-5);
    color: var(--color-text-muted);
  }
  .columns {
    display: grid;
    grid-template-columns: 220px minmax(0, 520px);
    gap: var(--space-5);
    align-items: start;
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  ul {
    margin: 0;
    padding: var(--space-1);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    list-style: none;
  }
  li button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 32px;
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--color-text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  li button:hover {
    background: var(--color-surface-hover);
  }
  li button.active {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    padding: 0 6px;
    border-radius: var(--radius-full);
    background: var(--color-surface-raised);
    color: var(--color-text-muted);
    font-size: var(--text-xs);
  }
  .count {
    color: var(--color-text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
  }
  .actions {
    display: flex;
    gap: var(--space-2);
  }
  .spacer {
    flex: 1;
  }
  .hint {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  hr {
    width: 100%;
    margin: 0;
    border: 0;
    border-top: 1px solid var(--color-border);
  }
</style>
