<script lang="ts">
  // "Hız sınırı" tab of the progress window: a limit for this download only.
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import FormField from "../molecules/FormField.svelte";
  import { api } from "../api/client";
  import { t } from "../i18n/index.svelte";

  /** `undefined` until the engine answered. */
  let { ids, current }: { ids: number[]; current: number | null | undefined } = $props();

  let enabled = $state(false);
  let limitKb = $state("");
  let saved = $state(false);
  let loaded = false;
  // Takes the engine's value once; afterwards the form belongs to the user.
  $effect(() => {
    if (loaded || current === undefined) return;
    loaded = true;
    enabled = current !== null;
    limitKb = current !== null ? String(Math.round(current / 1024)) : "500";
  });

  const parsed = $derived(Number.parseInt(limitKb, 10));
  const valid = $derived(!enabled || (Number.isFinite(parsed) && parsed > 0));

  async function apply() {
    const limit = enabled ? parsed * 1024 : null;
    // Media downloads have several parts; the limit applies to each of them.
    await Promise.all(ids.map((id) => api.setSpeedLimit(id, limit)));
    saved = true;
  }
</script>

<div class="panel">
  <Toggle bind:checked={enabled} label={t("limit.enable")} />
  <FormField label={t("limit.value")}>
    <Input
      type="number"
      min="1"
      bind:value={limitKb}
      disabled={!enabled}
      invalid={!valid}
      oninput={() => (saved = false)}
    />
  </FormField>
  <p class="note">{t("limit.hint")}</p>
  <div class="actions">
    {#if saved}<span class="saved">{t("limit.saved")}</span>{/if}
    <Button variant="primary" label={t("limit.apply")} disabled={!valid} onclick={apply} />
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-top: var(--space-2);
  }
  .actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }
  .note {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  .saved {
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
</style>
