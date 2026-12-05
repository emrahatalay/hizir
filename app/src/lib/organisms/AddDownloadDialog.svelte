<script lang="ts">
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import Select from "../atoms/Select.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import { queueOptions } from "../stores/bulk";
  import { settings } from "../stores/settings.svelte";
  import FormField from "../molecules/FormField.svelte";
  import UrlInput from "../molecules/UrlInput.svelte";
  import { api } from "../api/client";
  import { t } from "../i18n/index.svelte";
  import { ui } from "../stores/ui.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let url = $state("");
  let mirrors = $state("");
  let fileName = $state("");
  let directory = $state<string | null>(null);
  let checksum = $state("");
  let startPaused = $state(false);
  let queue = $state("0");
  const queues = $derived(settings.value ? queueOptions() : []);
  let submitted = $state(false);
  let error = $state("");

  const isUrl = (text: string) => /^https?:\/\/\S+$/i.test(text.trim());
  const invalid = $derived(submitted && !isUrl(url));

  $effect(() => {
    if (ui.addDialogOpen && dialog && !dialog.open) {
      reset();
      dialog.showModal();
      if (ui.addDialogUrl) url = ui.addDialogUrl;
      else void paste(true);
    }
  });

  function reset(): void {
    url = mirrors = fileName = checksum = error = "";
    directory = null;
    startPaused = submitted = false;
  }

  async function paste(onlyIfUrl = false): Promise<void> {
    const text = (await api.readClipboard()).trim();
    if (!onlyIfUrl || isUrl(text)) url = text;
  }

  async function chooseFolder(): Promise<void> {
    directory = (await api.pickFolder()) ?? directory;
  }

  function close(): void {
    dialog?.close();
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    submitted = true;
    if (!isUrl(url)) return;
    const sources = [url, ...mirrors.split(/\s+/)].map((s) => s.trim()).filter(isUrl);
    try {
      await api.add({
        sources,
        directory: directory ?? undefined,
        fileName: fileName.trim() || undefined,
        headers: [],
        checksum: checksum.trim()
          ? { algorithm: "sha256", expected: checksum.trim().toLowerCase() }
          : undefined,
        startPaused,
        queue: Number(queue),
      });
      close();
    } catch (failure) {
      error = String(failure);
    }
  }
</script>

<dialog bind:this={dialog} onclose={() => (ui.addDialogOpen = false)} aria-labelledby="add-title">
  <form onsubmit={submit}>
    <h2 id="add-title">{t("add.title")}</h2>
    <FormField label={t("add.url")} hint={invalid ? t("add.invalid") : error || undefined}>
      <UrlInput bind:value={url} {invalid} onpaste={() => paste()} />
    </FormField>
    <FormField label={t("add.folder")}>
      <div class="folder">
        <span class="path">{directory ?? t("add.defaultFolder")}</span>
        <Button icon="folder" label={t("add.choose")} onclick={chooseFolder} />
      </div>
    </FormField>
    <details>
      <summary>{t("add.advanced")}</summary>
      <div class="advanced">
        <FormField label={t("add.fileName")}><Input bind:value={fileName} /></FormField>
        <FormField label={t("add.mirrors")}>
          <textarea bind:value={mirrors} rows="2" spellcheck="false"></textarea>
        </FormField>
        <FormField label={t("add.checksum")}>
          <Input bind:value={checksum} spellcheck={false} />
        </FormField>
        {#if queues.length > 1}
          <FormField label={t("queue.label")}>
            <Select bind:value={queue} options={queues} label={t("queue.label")} />
          </FormField>
        {/if}
        <Toggle bind:checked={startPaused} label={t("add.startPaused")} />
      </div>
    </details>
    <footer>
      <Button variant="ghost" label={t("add.cancel")} onclick={close} />
      <Button variant="primary" type="submit" icon="download" label={t("add.submit")} />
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
  dialog[open] {
    animation: appear var(--duration-medium) var(--ease);
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.98);
    }
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
  }
  .folder {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
  }
  details summary {
    cursor: pointer;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  .advanced {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }
  textarea {
    resize: vertical;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    user-select: text;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
