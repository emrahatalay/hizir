<script lang="ts">
  let {
    checked = $bindable(false),
    label,
    onchange,
  }: { checked?: boolean; label: string; onchange?: (checked: boolean) => void } = $props();
</script>

<label class="toggle">
  <input
    type="checkbox"
    role="switch"
    bind:checked
    onchange={(event) => onchange?.(event.currentTarget.checked)}
  />
  <span class="track" aria-hidden="true"><span class="thumb"></span></span>
  <span class="label">{label}</span>
</label>

<style>
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    cursor: pointer;
  }
  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .track {
    position: relative;
    flex: none;
    width: 32px;
    height: 18px;
    border-radius: var(--radius-full);
    background: var(--color-border-strong);
    transition: background-color var(--duration-fast) var(--ease);
  }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #fff;
    box-shadow: var(--shadow-sm);
    transition: transform var(--duration-fast) var(--ease);
  }
  input:checked + .track {
    background: var(--color-accent);
  }
  input:checked + .track .thumb {
    transform: translateX(14px);
  }
  input:focus-visible + .track {
    box-shadow: var(--focus-ring);
  }
</style>
