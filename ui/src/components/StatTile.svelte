<script lang="ts">
  interface Props {
    label: string;
    value: string;
    highlight?: boolean;
    warn?: boolean;
    note?: string | null;
  }

  let { label, value, highlight = false, warn = false, note = null }: Props = $props();
</script>

<div class="tile">
  <div class="val tabular" class:highlight class:warn>{value}</div>
  <div class="lbl">{label}</div>
  {#if note}
    <div class="note">{note}</div>
  {/if}
</div>

<style>
  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 7px 9px;
    background: var(--surface-card);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--radius-card);
    min-width: 0;
  }

  .val {
    font-size: 17px;
    font-weight: 600;
    line-height: 1.2;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .val.highlight {
    font-weight: 700;
    color: var(--accent);
  }

  .val.warn {
    font-weight: 700;
    color: var(--danger);
  }

  .lbl {
    font-size: 10.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .note {
    font-size: 10px;
    font-weight: 600;
    color: var(--danger);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
