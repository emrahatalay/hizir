<script lang="ts">
  // Per-site user name and password (HTTP Basic). Edited in place; the parent saves.
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import type { SiteLogin } from "../api/bindings/SiteLogin";
  import { t } from "../i18n/index.svelte";

  let { logins = $bindable() }: { logins: SiteLogin[] } = $props();

  function add(): void {
    logins.push({ host: "", username: "", password: "", hasPassword: false });
  }
</script>

<div class="list">
  {#each logins as login, index (index)}
    <div class="login">
      <Input
        bind:value={login.host}
        placeholder={t("logins.host")}
        aria-label={t("logins.host")}
        spellcheck={false}
      />
      <Input
        bind:value={login.username}
        placeholder={t("logins.username")}
        aria-label={t("logins.username")}
        autocomplete="off"
        spellcheck={false}
      />
      <Input
        type="password"
        bind:value={login.password}
        placeholder={login.hasPassword ? t("logins.passwordSaved") : t("logins.password")}
        aria-label={t("logins.password")}
        autocomplete="new-password"
      />
      <Button
        icon="trash"
        iconOnly
        variant="ghost"
        label={t("logins.remove")}
        onclick={() => logins.splice(index, 1)}
      />
    </div>
  {/each}
  <div>
    <Button icon="plus" label={t("logins.add")} onclick={add} />
  </div>
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .login {
    display: grid;
    grid-template-columns: 1.3fr 1fr 1fr auto;
    gap: var(--space-2);
    align-items: center;
  }
</style>
