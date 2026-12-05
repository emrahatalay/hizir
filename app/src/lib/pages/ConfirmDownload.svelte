<script lang="ts">
  import Select from "../atoms/Select.svelte";
  import { queueOptions } from "../stores/bulk";
  import { settings } from "../stores/settings.svelte";

  // IDM-style "download file info" dialog: what the server says about the file and where it
  // will be saved, editable before the download starts.
  import { onMount } from "svelte";
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import FormField from "../molecules/FormField.svelte";
  import InfoGrid from "../molecules/InfoGrid.svelte";
  import DialogLayout from "../templates/DialogLayout.svelte";
  import { api } from "../api/client";
  import type { DownloadPreview } from "../api/bindings/DownloadPreview";
  import type { NewDownload } from "../api/bindings/NewDownload";
  import { formatBytes } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";

  let { offer }: { offer: number } = $props();

  let download = $state<NewDownload | null>(null);
  let preview = $state<DownloadPreview | null>(null);
  let fileName = $state("");
  let directory = $state("");
  let loading = $state(true);
  let busy = $state(false);
  let error = $state("");

  onMount(async () => {
    download = await api.getOffer(offer);
    if (!download) {
      error = t("confirm.gone");
      loading = false;
      return;
    }
    try {
      preview = await api.preview(download);
      fileName = preview.fileName;
      directory = preview.directory;
    } catch (failure) {
      // The server could not be asked; the download may still work, so it can be started.
      error = t("confirm.probeFailed", { error: String(failure) });
      fileName = download.fileName ?? "";
    } finally {
      loading = false;
    }
  });

  const url = $derived(download?.sources[0] ?? "");
  const host = $derived.by(() => {
    try {
      return new URL(url).host;
    } catch {
      return url;
    }
  });
  const facts = $derived([
    { label: t("confirm.address"), value: url },
    { label: t("confirm.host"), value: host },
    {
      label: t("confirm.size"),
      value: loading
        ? t("confirm.loading")
        : preview?.size != null
          ? formatBytes(preview.size, i18n.language)
          : t("row.unknownSize"),
      strong: true,
    },
    {
      label: t("confirm.resumable"),
      value: loading ? "…" : preview?.resumable ? t("confirm.yes") : t("confirm.no"),
    },
  ]);

  let queue = $state("0");
  const queues = $derived(settings.value ? queueOptions() : []);

  async function chooseFolder(): Promise<void> {
    directory = (await api.pickFolder()) ?? directory;
  }

  async function start(paused: boolean): Promise<void> {
    if (!download || busy) return;
    busy = true;
    try {
      await api.acceptOffer(offer, {
        ...download,
        fileName: fileName.trim() || download.fileName,
        directory: directory || download.directory,
        startPaused: paused,
        queue: Number(queue),
      });
    } catch (failure) {
      error = String(failure);
      busy = false;
    }
  }
</script>

<DialogLayout title={t("confirm.title")}>
  <InfoGrid items={facts} />
  <FormField label={t("confirm.fileName")}>
    <Input bind:value={fileName} spellcheck={false} disabled={loading} />
  </FormField>
  <FormField label={t("add.folder")}>
    <div class="folder">
      <span class="path" title={directory}>{directory || t("add.defaultFolder")}</span>
      <Button icon="folder" label={t("add.choose")} onclick={chooseFolder} />
    </div>
  </FormField>
  {#if queues.length > 1}
    <FormField label={t("queue.label")}>
      <Select bind:value={queue} options={queues} label={t("queue.label")} />
    </FormField>
  {/if}
  {#if error}<p class="error">{error}</p>{/if}

  {#snippet footer()}
    <Button variant="ghost" label={t("add.cancel")} onclick={() => api.dismissOffer(offer)} />
    <Button label={t("confirm.later")} disabled={!download || busy} onclick={() => start(true)} />
    <Button
      variant="primary"
      icon="download"
      label={t("confirm.start")}
      disabled={!download || busy}
      onclick={() => start(false)}
    />
  {/snippet}
</DialogLayout>

<style>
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
  .error {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-sm);
  }
</style>
