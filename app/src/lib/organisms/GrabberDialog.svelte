<script lang="ts">
  // Site grabber: crawls a site from a start page and opens the link picker with the files
  // it found.
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import Select from "../atoms/Select.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import FormField from "../molecules/FormField.svelte";
  import { api } from "../api/client";
  import type { GrabOptions } from "../api/bindings/GrabOptions";
  import type { GrabProgress } from "../api/bindings/GrabProgress";
  import { t } from "../i18n/index.svelte";
  import { ui } from "../stores/ui.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let options = $state<GrabOptions>({
    url: "",
    depth: 1,
    sameSite: true,
    extensions: "",
    maxPages: 50,
  });
  let depth = $state("1");
  let busy = $state(false);
  let error = $state("");
  let progress = $state<GrabProgress | null>(null);

  const valid = $derived(/^https?:\/\/\S+$/i.test(options.url.trim()));
  const depths = $derived(
    [0, 1, 2, 3, 4, 5].map((value) => ({
      value: String(value),
      label: value === 0 ? t("grabber.depth0") : t("grabber.depthN", { count: value }),
    })),
  );

  $effect(() => {
    if (ui.grabberOpen && !dialog?.open) {
      error = "";
      dialog?.showModal();
    } else if (!ui.grabberOpen && dialog?.open) {
      dialog.close();
    }
  });

  async function start(): Promise<void> {
    if (!valid || busy) return;
    busy = true;
    error = "";
    progress = null;
    const stopListening = await api.onGrabProgress((next) => {
      progress = next;
    });
    try {
      const found = await api.grabSite({
        ...$state.snapshot(options),
        url: options.url.trim(),
        depth: Number(depth),
        maxPages: Math.max(1, Math.min(500, Number(options.maxPages) || 50)),
      });
      if (found === null) return;
      if (found === 0) error = t("grabber.none");
      else ui.grabberOpen = false;
    } catch (failure) {
      error = String(failure);
    } finally {
      stopListening();
      busy = false;
      progress = null;
    }
  }

  function cancelOrClose(): void {
    if (busy) {
      void api.cancelGrab();
    } else {
      ui.grabberOpen = false;
    }
  }
</script>

<dialog
  bind:this={dialog}
  onclose={() => {
    if (busy) void api.cancelGrab();
    ui.grabberOpen = false;
  }}
  aria-labelledby="grabber-title"
>
  <form
    class="body"
    onsubmit={(event) => {
      event.preventDefault();
      void start();
    }}
  >
    <h2 id="grabber-title">{t("grabber.title")}</h2>
    <p>{t("grabber.body")}</p>
    <FormField label={t("grabber.url")} hint={error || undefined}>
      <Input
        bind:value={options.url}
        placeholder="https://example.com/downloads/"
        spellcheck={false}
        disabled={busy}
      />
    </FormField>
    <div class="grid">
      <FormField label={t("grabber.depth")}>
        <Select bind:value={depth} options={depths} label={t("grabber.depth")} />
      </FormField>
      <FormField label={t("grabber.maxPages")}>
        <Input type="number" min="1" max="500" bind:value={options.maxPages} disabled={busy} />
      </FormField>
    </div>
    <FormField label={t("grabber.extensions")}>
      <Input
        bind:value={options.extensions}
        placeholder={t("grabber.extensionsHint")}
        spellcheck={false}
        disabled={busy}
      />
    </FormField>
    <Toggle bind:checked={options.sameSite} label={t("grabber.sameSite")} />
    <footer>
      {#if busy}
        <span class="busy">
          {progress
            ? t("grabber.progress", { pages: progress.pages, files: progress.files })
            : t("grabber.busy")}
        </span>
      {/if}
      <Button variant="ghost" label={t("add.cancel")} onclick={cancelOrClose} />
      <Button
        type="submit"
        variant="primary"
        icon="search"
        label={t("grabber.start")}
        disabled={!valid || busy}
      />
    </footer>
  </form>
</dialog>

<style>
  dialog {
    width: min(520px, calc(100vw - 48px));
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
    font-size: var(--text-lg);
  }
  p {
    margin: 0;
    color: var(--color-text-muted);
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-3);
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
  .busy {
    margin-right: auto;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
</style>
