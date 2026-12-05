<script lang="ts">
  import SettingsPanel from "../organisms/SettingsPanel.svelte";
  import SettingsLayout from "../templates/SettingsLayout.svelte";
  import { settings } from "../stores/settings.svelte";
</script>

<SettingsLayout>
  {#if settings.value}<SettingsPanel initial={settings.value} />{/if}
</SettingsLayout>
