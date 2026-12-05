<script lang="ts">
  // "Bitince" tab of the progress window: actions run by the app when this download completes,
  // even if the window is closed by then.
  import Toggle from "../atoms/Toggle.svelte";
  import { api, type AfterDone } from "../api/client";
  import { t } from "../i18n/index.svelte";

  let { ids }: { ids: number[] } = $props();

  let actions: AfterDone = $state({
    openFile: false,
    revealFile: false,
    playSound: false,
    powerOff: false,
  });
  let ready = $state(false);

  $effect(() => {
    const first = ids[0];
    void api.getAfterDone(first).then((value) => {
      actions = value;
      ready = true;
    });
  });

  $effect(() => {
    const snapshot = { ...actions };
    if (ready) void api.setAfterDone(ids, snapshot);
  });
</script>

<div class="panel">
  <p class="hint">{t("after.hint")}</p>
  <Toggle bind:checked={actions.openFile} label={t("after.openFile")} />
  <Toggle bind:checked={actions.revealFile} label={t("after.revealFile")} />
  <Toggle bind:checked={actions.playSound} label={t("after.playSound")} />
  <Toggle bind:checked={actions.powerOff} label={t("after.powerOff")} />
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-top: var(--space-2);
  }
  .hint {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
</style>
