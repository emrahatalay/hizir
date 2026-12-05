<script lang="ts">
  // Confirms removing lines from the list, optionally deleting their files too.
  import Button from "../atoms/Button.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import { api } from "../api/client";
  import { t } from "../i18n/index.svelte";
  import { downloads } from "../stores/downloads.svelte";
  import { ui } from "../stores/ui.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let deleteFiles = $state(false);

  const items = $derived(ui.removeRequest ?? []);
  const single = $derived(items.length === 1 ? downloads.display(items[0]) : undefined);

  $effect(() => {
    if (ui.removeRequest && !dialog?.open) {
      deleteFiles = false;
      dialog?.showModal();
    } else if (!ui.removeRequest && dialog?.open) {
      dialog.close();
    }
  });

  async function confirm(): Promise<void> {
    const ids = items.flatMap((item) => item.ids);
    ui.removeRequest = null;
    await Promise.allSettled(ids.map((id) => api.remove(id, deleteFiles)));
  }
</script>

<dialog bind:this={dialog} onclose={() => (ui.removeRequest = null)} aria-labelledby="remove-title">
  <div class="body">
    <h2 id="remove-title">
      {single
        ? t("remove.titleOne", { name: single.fileName ?? single.url })
        : t("remove.titleMany", { count: items.length })}
    </h2>
    <p>{t("remove.body")}</p>
    <Toggle bind:checked={deleteFiles} label={t("remove.deleteFiles")} />
    <footer>
      <Button variant="ghost" label={t("add.cancel")} onclick={() => (ui.removeRequest = null)} />
      <Button
        variant={deleteFiles ? "danger" : "primary"}
        icon="trash"
        label={deleteFiles ? t("remove.confirmWithFiles") : t("remove.confirm")}
        onclick={confirm}
      />
    </footer>
  </div>
</dialog>

<style>
  dialog {
    width: min(460px, calc(100vw - 48px));
    padding: 0;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface-raised);
    color: var(--color-text);
    box-shadow: var(--shadow-lg);
  }
  dialog::backdrop {
    background: var(--color-overlay);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-5);
  }
  h2 {
    margin: 0;
    overflow-wrap: anywhere;
    font-size: var(--text-lg);
  }
  p {
    margin: 0;
    color: var(--color-text-muted);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
</style>
