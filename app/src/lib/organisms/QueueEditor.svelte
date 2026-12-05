<script lang="ts" module>
  /** What the editor changes: the main queue keeps these in the top-level settings. */
  export type QueueDraft = {
    id: number;
    name: string;
    maxConcurrent: number;
    window: QueueWindow | null;
  };
  import type { QueueWindow } from "../api/bindings/QueueWindow";
</script>

<script lang="ts">
  // One queue: name, parallel downloads, and when it may run (time window and weekdays).
  import Input from "../atoms/Input.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import FormField from "../molecules/FormField.svelte";
  import { EVERY_DAY, hasDay, toMinutes, toTime, toggleDay } from "../domain/schedule";
  import { t, type MessageKey } from "../i18n/index.svelte";

  let { queue, onchange }: { queue: QueueDraft; onchange: (next: QueueDraft) => void } = $props();

  const DAYS: MessageKey[] = [
    "day.mon",
    "day.tue",
    "day.wed",
    "day.thu",
    "day.fri",
    "day.sat",
    "day.sun",
  ];

  const scheduled = $derived(queue.window !== null);
  const range = $derived(
    queue.window ?? { startMinute: 23 * 60, stopMinute: 7 * 60, days: EVERY_DAY },
  );

  function update(patch: Partial<QueueDraft>): void {
    onchange({ ...queue, ...patch });
  }

  function updateWindow(patch: Partial<QueueWindow>): void {
    update({ window: { ...range, ...patch } });
  }
</script>

<div class="editor">
  {#if queue.id !== 0}
    <FormField label={t("queue.name")}>
      <Input value={queue.name} oninput={(event) => update({ name: event.currentTarget.value })} />
    </FormField>
  {/if}
  <FormField label={t("queue.maxConcurrent")}>
    <Input
      type="number"
      min="1"
      max="32"
      value={queue.maxConcurrent}
      oninput={(event) => {
        const value = Number.parseInt(event.currentTarget.value, 10);
        if (Number.isFinite(value)) update({ maxConcurrent: Math.min(32, Math.max(1, value)) });
      }}
    />
  </FormField>

  <Toggle
    checked={scheduled}
    label={t("queue.scheduled")}
    onchange={(checked) => update({ window: checked ? range : null })}
  />
  {#if scheduled}
    <div class="times">
      <FormField label={t("queue.start")}>
        <Input
          type="time"
          value={toTime(range.startMinute)}
          oninput={(event) => updateWindow({ startMinute: toMinutes(event.currentTarget.value) })}
        />
      </FormField>
      <FormField label={t("queue.stop")}>
        <Input
          type="time"
          value={toTime(range.stopMinute)}
          oninput={(event) => updateWindow({ stopMinute: toMinutes(event.currentTarget.value) })}
        />
      </FormField>
    </div>
    <div class="days" role="group" aria-label={t("queue.days")}>
      {#each DAYS as day, index (day)}
        <button
          type="button"
          class:on={hasDay(range.days, index)}
          aria-pressed={hasDay(range.days, index)}
          onclick={() => updateWindow({ days: toggleDay(range.days, index) })}
        >
          {t(day)}
        </button>
      {/each}
    </div>
    <p class="hint">{t("queue.scheduleHint")}</p>
  {:else}
    <p class="hint">{t("queue.alwaysHint")}</p>
  {/if}
</div>

<style>
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .times {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-3);
  }
  .days {
    display: flex;
    gap: var(--space-1);
  }
  .days button {
    flex: 1;
    height: var(--control-height);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: none;
    color: var(--color-text-muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .days button.on {
    border-color: var(--color-accent);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .hint {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
</style>
