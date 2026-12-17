<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    label: string;
    description?: string | null;
    error?: string | null;
    stacked?: boolean;
    control: Snippet;
  }

  let { label, description = null, error = null, stacked = false, control }: Props = $props();
</script>

<div class="pref-row" class:stacked>
  <div class="meta">
    <div class="lbl">{label}</div>
    {#if description}
      <div class="desc">{description}</div>
    {/if}
    {#if error}
      <div class="err">{error}</div>
    {/if}
  </div>
  <div class="ctrl">
    {@render control()}
  </div>
</div>

<style>
  .pref-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 14px;
    border-bottom: var(--border-width) solid var(--border-subtle);
  }

  .pref-row:last-child {
    border-bottom: none;
  }

  .pref-row.stacked {
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
  }

  :global([data-platform="windows"]) .pref-row {
    background: var(--surface-card);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--radius-card);
    padding: 12px 14px;
  }

  .meta {
    min-width: 0;
    flex: 1;
  }

  .lbl {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .desc {
    margin-top: 2px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .err {
    margin-top: 3px;
    font-size: 11px;
    color: var(--danger);
    font-weight: 500;
  }

  .ctrl {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .pref-row.stacked .ctrl {
    width: 100%;
  }
</style>
