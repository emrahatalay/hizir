<script lang="ts">
  import { untrack } from "svelte";
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import Select from "../atoms/Select.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import FormField from "../molecules/FormField.svelte";
  import SegmentedControl from "../molecules/SegmentedControl.svelte";
  import SiteLoginList from "./SiteLoginList.svelte";
  import UpdateSection from "./UpdateSection.svelte";
  import { api } from "../api/client";
  import type { Settings } from "../api/bindings/Settings";
  import type { Theme } from "../api/bindings/Theme";
  import { t } from "../i18n/index.svelte";
  import { settings } from "../stores/settings.svelte";

  let { initial }: { initial: Settings } = $props();

  // Local editable copy; every change is saved after a short pause.
  // svelte-ignore state_referenced_locally
  let draft: Settings = $state(structuredClone($state.snapshot(initial)));
  let saved = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  let mode = $state<"adaptive" | "fixed">(draft.connections.mode);
  let fixedCount = $state(draft.connections.mode === "fixed" ? draft.connections.count : 8);
  let language = $state<"system" | "en" | "tr">(draft.language ?? "system");
  let limitKb = $state(
    draft.globalSpeedLimit ? String(Math.round(draft.globalSpeedLimit / 1024)) : "",
  );
  let quotaMb = $state(
    draft.hourlyQuota ? String(Math.round(draft.hourlyQuota / (1024 * 1024))) : "",
  );
  /** Queues, categories and shutdown are edited elsewhere: take the saved value at save time. */
  function withOthers(next: Settings): Settings {
    const saved = settings.value ?? initial;
    return {
      ...next,
      maxConcurrent: saved.maxConcurrent,
      queueWindow: saved.queueWindow,
      queues: saved.queues,
      categories: saved.categories,
      shutdownWhenDone: saved.shutdownWhenDone,
    };
  }

  function collect(): Settings {
    const limit = Number.parseInt(limitKb, 10);
    const quota = Number.parseInt(quotaMb, 10);
    return {
      ...$state.snapshot(draft),
      language: language === "system" ? null : language,
      connections:
        mode === "adaptive" ? { mode: "adaptive" } : { mode: "fixed", count: fixedCount },
      globalSpeedLimit: Number.isFinite(limit) && limit > 0 ? limit * 1024 : null,
      hourlyQuota: Number.isFinite(quota) && quota > 0 ? quota * 1024 * 1024 : null,
      proxy: draft.proxy?.trim() || null,
    };
  }

  $effect(() => {
    const next = collect();
    clearTimeout(timer);
    timer = setTimeout(async () => {
      await settings.save(untrack(() => withOthers(next)));
      saved = true;
      setTimeout(() => (saved = false), 1500);
    }, 400);
    return () => clearTimeout(timer);
  });

  // Login item state lives in the operating system, not in the saved settings.
  let autostart = $state(false);
  let autostartError = $state("");
  void api
    .getAutostart()
    .then((enabled) => (autostart = enabled))
    .catch(() => undefined);

  async function changeAutostart(enabled: boolean): Promise<void> {
    autostartError = "";
    try {
      autostart = await api.setAutostart(enabled);
    } catch (error) {
      autostart = !enabled;
      autostartError = String(error);
    }
  }

  async function chooseScanner(): Promise<void> {
    draft.virusScan.program = (await api.pickFile()) ?? draft.virusScan.program;
  }

  async function chooseFolder(): Promise<void> {
    draft.downloadDir = (await api.pickFolder()) ?? draft.downloadDir;
  }

  const themes = $derived<{ value: Theme; label: string }[]>([
    { value: "system", label: t("settings.theme.system") },
    { value: "light", label: t("settings.theme.light") },
    { value: "dark", label: t("settings.theme.dark") },
  ]);
</script>

<div class="panel">
  <header>
    <h1>{t("settings.title")}</h1>
    {#if saved}<span class="saved">{t("settings.saved")}</span>{/if}
  </header>

  <section>
    <h2>{t("settings.appearance")}</h2>
    <FormField label={t("settings.theme")}>
      <SegmentedControl bind:value={draft.theme} options={themes} label={t("settings.theme")} />
    </FormField>
    <FormField label={t("settings.language")}>
      <Select
        bind:value={language}
        label={t("settings.language")}
        options={[
          { value: "system", label: t("settings.language.system") },
          { value: "tr", label: "Türkçe" },
          { value: "en", label: "English" },
        ]}
      />
    </FormField>
  </section>

  <section>
    <h2>{t("settings.general")}</h2>
    <FormField label={t("settings.downloadDir")}>
      <div class="row">
        <Input value={draft.downloadDir} readonly />
        <Button icon="folder" label={t("add.choose")} onclick={chooseFolder} />
      </div>
    </FormField>
    <Toggle
      checked={autostart}
      label={t("settings.autostart")}
      onchange={(enabled) => void changeAutostart(enabled)}
    />
    {#if autostartError}<p class="error">{autostartError}</p>{/if}
    <Toggle bind:checked={draft.categorize} label={t("settings.categorize")} />
    <FormField label={t("settings.speedLimit")}>
      <Input type="number" min="0" bind:value={limitKb} />
    </FormField>
    <FormField label={t("settings.hourlyQuota")}>
      <Input type="number" min="0" bind:value={quotaMb} />
    </FormField>
    <p class="note">{t("settings.hourlyQuota.note")}</p>
  </section>

  <section>
    <h2>{t("settings.connections")}</h2>
    <SegmentedControl
      bind:value={mode}
      label={t("settings.connections")}
      options={[
        { value: "adaptive", label: t("settings.connections.adaptive") },
        { value: "fixed", label: t("settings.connections.fixed") },
      ]}
    />
    {#if mode === "fixed"}
      <Input type="number" min="1" max="32" bind:value={fixedCount} />
    {:else}
      <FormField label={t("settings.maxConnections")}>
        <Input type="number" min="1" max="32" bind:value={draft.maxConnections} />
      </FormField>
    {/if}
    <FormField label={t("settings.maxPerHost")}>
      <Input type="number" min="1" max="256" bind:value={draft.maxPerHost} />
    </FormField>
    <FormField label={t("settings.retries")}>
      <Input type="number" min="0" max="20" bind:value={draft.maxRetries} />
    </FormField>
  </section>

  <section>
    <h2>{t("settings.network")}</h2>
    <FormField label={t("settings.proxy")}>
      <Input bind:value={draft.proxy} placeholder="http://host:8080" spellcheck={false} />
    </FormField>
    <Toggle bind:checked={draft.captureBrowser} label={t("settings.browser")} />
    <Toggle bind:checked={draft.confirmDownloads} label={t("settings.confirmDownloads")} />
    <Toggle bind:checked={draft.showProgressWindow} label={t("settings.progressWindow")} />
  </section>

  <section>
    <h2>{t("settings.logins")}</h2>
    <p class="note">{t("settings.logins.note")}</p>
    <SiteLoginList bind:logins={draft.siteLogins} />
  </section>

  <UpdateSection bind:autoUpdate={draft.autoUpdate} />

  <section>
    <h2>{t("settings.virusScan")}</h2>
    <Toggle bind:checked={draft.virusScan.enabled} label={t("settings.virusScan.enabled")} />
    <FormField label={t("settings.virusScan.program")}>
      <div class="row">
        <Input
          bind:value={draft.virusScan.program}
          placeholder={t("settings.virusScan.programHint")}
          spellcheck={false}
        />
        <Button icon="file" label={t("add.choose")} onclick={chooseScanner} />
      </div>
    </FormField>
    <FormField label={t("settings.virusScan.arguments")}>
      <Input bind:value={draft.virusScan.arguments} spellcheck={false} />
    </FormField>
    <p class="note">{t("settings.virusScan.note")}</p>
  </section>
</div>

<style>
  .panel {
    max-width: 560px;
    padding: var(--space-5) var(--space-6) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }
  header {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }
  h1 {
    margin: 0;
    font-size: var(--text-xl);
  }
  .saved {
    color: var(--color-success);
    font-size: var(--text-sm);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .note {
    margin: 0;
    color: var(--color-text-subtle);
    font-size: var(--text-sm);
  }
  .error {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-sm);
  }
</style>
